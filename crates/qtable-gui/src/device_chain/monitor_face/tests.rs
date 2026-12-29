use super::*;
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Point, Rectangle, Size, keyboard, mouse};
use qtable_engine::engine::Engine;
use qtable_engine::model::NewDevice;
use qtable_engine::source::Source;
use std::time::Duration;

pub(super) fn app() -> (App, DeviceId) {
    let mut app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let track = app.project().tracks[0].id;
    let _ = crate::update::update(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(track, false)),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let id = app.project().track(track).unwrap().devices[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: true,
        }),
    );
    super::super::reconcile(&mut app);
    (app, id)
}

pub(super) fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

pub(super) fn act(app: &mut App, action: Action) {
    send(app, msg(action));
}

pub(super) fn settings(app: &App, id: DeviceId) -> MonitorDevice {
    match &app.project().device(id).unwrap().1.kind {
        DeviceKind::Monitor(settings) => settings.clone(),
        _ => unreachable!("a Monitor"),
    }
}

pub(super) fn row(
    address: &str,
    args: Vec<OscType>,
    last_seen: Instant,
    at: Instant,
) -> AddressRow {
    let _ = at;
    AddressRow {
        output: TrackId(1),
        address: address.into(),
        last_args: args,
        count: 7,
        rate: 3.0,
        last_seen,
        source: Source::clip(TrackId(1), qtable_engine::model::ClipId(1), 0),
    }
}

pub(super) fn message(
    address: &str,
    sent: Instant,
    track: Option<u64>,
) -> (SentMessage, SystemTime) {
    (
        SentMessage {
            at: sent,
            output: TrackId(1),
            track: track.map(TrackId),
            source: track.map_or(Source::Output(TrackId(1)), |track| {
                Source::clip(TrackId(track), qtable_engine::model::ClipId(1), 0)
            }),
            kind: qtable_engine::sent::MessageKind::Event,
            address: address.into(),
            args: vec![OscType::Float(0.5), OscType::Int(3)],
        },
        UNIX_EPOCH + Duration::from_millis(1_000_000_123),
    )
}

pub(super) fn feed(
    rows: Vec<AddressRow>,
    log: Vec<(SentMessage, SystemTime)>,
    at: Instant,
) -> Feed {
    Feed {
        at,
        rows,
        log,
        dropped: 0,
        changed: HashMap::new(),
    }
}

fn filtered(text: &str) -> MonitorDevice {
    MonitorDevice {
        filter: text.into(),
        ..Default::default()
    }
}

#[test]
fn arguments_read_as_the_clip_editor_reads_them() {
    assert_eq!(
        args_text(&[
            OscType::Float(0.5),
            OscType::Int(-3),
            OscType::String("go".into()),
            OscType::Bool(true),
            OscType::Float(0.123),
        ]),
        "0.50 -3 go true 0.123"
    );
    let colour = |alpha| qtable_engine::sent::OscColor {
        red: 255,
        green: 136,
        blue: 0,
        alpha,
    };
    let colours = [255, 128].map(|alpha| OscType::Color(colour(alpha)));
    assert_eq!(args_text(&colours), "#FF8800 #FF880080");
    assert_eq!(args_text(&[]), "");
}

#[test]
fn text_that_would_read_as_a_colour_is_in_quotes() {
    let text = |text: &str| args_text(&[OscType::String(text.into())]);
    assert_eq!(text("#FF8800"), "\"#FF8800\"");
    assert_eq!(text("#ff880080"), "\"#ff880080\"");
    // Other text is written bare, as it was, a number's too.
    for bare in ["go", "#1", "#FF88", "1", "true", "two words", ""] {
        assert_eq!(text(bare), bare);
    }
}

#[test]
fn table_rows_carry_address_arguments_rate_count_and_age() {
    let start = Instant::now();
    let now = start + Duration::from_millis(2500);
    let feed = feed(
        vec![row("/a", vec![OscType::Float(1.0)], start, now)],
        vec![],
        now,
    );
    let (rows, rate) = table(&feed, &MonitorDevice::default(), &Baseline::new(), false);
    assert_eq!(
        rows,
        [TableRow {
            snapshot: inspection::Snapshot {
                at: start,
                address: "/a".into(),
                args: vec![OscType::Float(1.0)],
            },
            output: TrackId(1),
            address: "/a".into(),
            source: Source::clip(TrackId(1), qtable_engine::model::ClipId(1), 0),
            args: "1.00".into(),
            rate: "3".into(),
            count: 7,
            age: "2 s".into(),
            level: 0.0,
        }]
    );
    assert_eq!(rate, 3.0);
}

#[test]
fn ages_step_from_milliseconds_to_hours() {
    for (age, text) in [
        (Duration::from_millis(40), "40 ms"),
        (Duration::from_millis(999), "999 ms"),
        (Duration::from_secs(1), "1 s"),
        (Duration::from_secs(59), "59 s"),
        (Duration::from_secs(60), "1 m"),
        (Duration::from_secs(3599), "59 m"),
        (Duration::from_secs(7200), "2 h"),
    ] {
        assert_eq!(age_text(age), text);
    }
}

#[test]
fn a_row_that_just_changed_is_lit_and_fades_over_the_fade_window() {
    let now = Instant::now();
    let at = |ago: Duration| {
        let feed = feed(vec![row("/a", vec![], now - ago, now)], vec![], now);
        table(&feed, &MonitorDevice::default(), &Baseline::new(), false).0[0].level
    };
    assert_eq!(at(Duration::ZERO), 1.0);
    let half = at(FADE_WINDOW / 2);
    assert!((half - 0.5).abs() < 0.01, "{half}");
    assert_eq!(at(FADE_WINDOW), 0.0);
    assert_eq!(at(FADE_WINDOW * 3), 0.0);
}

#[test]
fn a_row_changes_when_its_arguments_differ_from_the_read_before_not_on_every_message() {
    let start = Instant::now();
    let later = |ms| start + Duration::from_millis(ms);
    let key = |address: &str| (TrackId(1), address.to_owned());
    let with = |address: &str, args: Vec<OscType>, last_seen| AddressRow {
        last_args: args,
        ..row(address, vec![], last_seen, last_seen)
    };

    let first = vec![
        with("/same", vec![OscType::Float(0.5)], start),
        with("/moves", vec![OscType::Float(0.0)], start),
    ];
    let mut before = feed(first.clone(), vec![], start);
    before.changed = changed_since(None, &first);
    assert_eq!(before.changed[&key("/same")], start, "new rows are fresh");

    let second = vec![
        with("/same", vec![OscType::Float(0.5)], later(500)),
        with("/moves", vec![OscType::Float(0.1)], later(100)),
        with("/new", vec![], later(100)),
    ];
    let changed = changed_since(Some(&before), &second);
    assert_eq!(changed[&key("/same")], start, "the same value again");
    assert_eq!(changed[&key("/moves")], later(100), "a new value");
    assert_eq!(changed[&key("/new")], later(100));

    // The accent follows the change, not the message.
    let mut now = feed(second, vec![], later(600));
    now.changed = changed;
    let rows = table(&now, &MonitorDevice::default(), &Baseline::new(), false).0;
    let level = |address: &str| rows.iter().find(|r| r.address == address).unwrap().level;
    assert_eq!(
        level("/same"),
        0.0,
        "resent 500 ms ago, changed long before"
    );
    assert!(level("/moves") == 0.0, "changed 500 ms ago: past the fade");
    let mut soon = now;
    soon.at = later(200);
    let rows = table(&soon, &MonitorDevice::default(), &Baseline::new(), false).0;
    let level = |address: &str| rows.iter().find(|r| r.address == address).unwrap().level;
    assert!(level("/moves") > 0.3, "changed 100 ms ago: lit");
}

#[test]
fn a_paused_table_shows_no_row_lit() {
    let now = Instant::now();
    let feed = feed(vec![row("/a", vec![], now, now)], vec![], now);
    assert_eq!(
        table(&feed, &MonitorDevice::default(), &Baseline::new(), false).0[0].level,
        1.0
    );
    assert_eq!(
        table(&feed, &MonitorDevice::default(), &Baseline::new(), true).0[0].level,
        0.0
    );
}

#[test]
fn the_filter_keeps_addresses_that_contain_its_text() {
    let now = Instant::now();
    let feed = feed(
        vec![
            row("/kick", vec![], now, now),
            row("/snare", vec![], now, now),
            row("/hat/kick", vec![], now, now),
        ],
        vec![message("/kick", now, None), message("/snare", now, None)],
        now,
    );
    let addresses = |rows: Vec<TableRow>| rows.into_iter().map(|r| r.address).collect::<Vec<_>>();
    assert_eq!(
        addresses(table(&feed, &filtered("kick"), &Baseline::new(), false).0),
        ["/kick", "/hat/kick"]
    );
    assert_eq!(
        log(&feed, &filtered("snare"), None, 0)
            .into_iter()
            .map(|line| line.address)
            .collect::<Vec<_>>(),
        ["/snare"]
    );
    assert_eq!(
        table(&feed, &filtered("nothing"), &Baseline::new(), false).0,
        []
    );
}

#[test]
fn clear_hides_log_lines_at_or_before_the_clear_instant() {
    let start = Instant::now();
    let cleared = start + Duration::from_secs(1);
    let now = start + Duration::from_secs(2);
    let feed = feed(
        vec![],
        vec![
            message("/new", cleared + Duration::from_millis(1), None),
            message("/at", cleared, None),
            message("/old", start, None),
        ],
        now,
    );
    let settings = MonitorDevice::default();
    assert_eq!(
        log(&feed, &settings, Some(cleared), 0)
            .iter()
            .map(|l| l.address.as_str())
            .collect::<Vec<_>>(),
        ["/new"]
    );
    assert_eq!(log(&feed, &settings, None, 0).len(), 3);
}

fn counted_row(address: &str, count: u64, now: Instant) -> AddressRow {
    AddressRow {
        count,
        ..row(address, vec![], now, now)
    }
}

#[test]
fn clear_counts_again_from_the_clear_and_hides_rows_that_have_not_sent_since() {
    let now = Instant::now();
    let baseline: Baseline = [
        ((TrackId(1), "/hot".to_owned()), 4000),
        ((TrackId(1), "/quiet".to_owned()), 7),
        ((TrackId(1), "/reset".to_owned()), 9),
    ]
    .into();
    let feed = feed(
        vec![
            counted_row("/hot", 4001, now),
            counted_row("/quiet", 7, now),
            counted_row("/fresh", 3, now),
            // The engine's log started over (the tap went off and on): below its baseline.
            counted_row("/reset", 2, now),
        ],
        vec![],
        now,
    );
    let (rows, rate) = table(&feed, &MonitorDevice::default(), &baseline, false);
    assert_eq!(
        rows.iter()
            .map(|r| (r.address.as_str(), r.count))
            .collect::<Vec<_>>(),
        [("/hot", 1), ("/fresh", 3), ("/reset", 2)]
    );
    assert_eq!(rate, 9.0, "the rate adds up what is shown");
    assert_eq!(
        table(&feed, &MonitorDevice::default(), &Baseline::new(), false)
            .0
            .len(),
        4
    );
}

#[test]
fn log_lines_keep_the_feeds_newest_first_order_and_carry_each_messages_source() {
    let now = Instant::now();
    let feed = feed(
        vec![],
        vec![
            message("/b", now, Some(2)),
            message("/a", now, Some(1)),
            message("/loose", now, None),
        ],
        now,
    );
    let lines = log(&feed, &MonitorDevice::default(), None, 0);
    assert_eq!(
        lines
            .iter()
            .map(|l| (l.address.as_str(), l.source))
            .collect::<Vec<_>>(),
        [
            (
                "/b",
                Source::clip(TrackId(2), qtable_engine::model::ClipId(1), 0)
            ),
            (
                "/a",
                Source::clip(TrackId(1), qtable_engine::model::ClipId(1), 0)
            ),
            ("/loose", Source::Output(TrackId(1))),
        ]
    );
    assert_eq!(lines[0].args, "0.50 3");
}

/// Outputs "a" and "b"; track 1 routes to a, track 2 to both, track 3 to none of its own and
/// follows its group, which routes to b; group 10 holds tracks 3 and 4.
fn routed() -> qtable_engine::model::Project {
    use qtable_engine::model::{Project, Route, Scene, SceneFollowActions, SceneId, Track};
    let mut project = Project {
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        tracks: ["one", "two", "three", "four"]
            .iter()
            .zip(1..)
            .map(|(name, id)| Track::new(TrackId(id), *name, 1))
            .collect(),
        outputs: vec![
            Track::new_output(TrackId(1001), "a", "127.0.0.1", 9000),
            Track::new_output(TrackId(1002), "b", "127.0.0.1", 9001),
        ],
        ..Project::default()
    };
    project.tracks[0].route = Route::single(TrackId(1001));
    project.tracks[1].route = Route::Outputs(vec![TrackId(1001), TrackId(1002)]);
    project.tracks[2].route = Route::Group;
    project.tracks[3].route = Route::single(TrackId(1001));
    let mut group = Track::new_group(TrackId(10), "group", 1);
    group.route = Route::single(TrackId(1002));
    project.insert_group(group, &[TrackId(3), TrackId(4)]);
    project.validate().unwrap();
    project
}

#[test]
fn one_address_sent_to_two_outputs_reads_as_two_rows_that_name_their_outputs() {
    let project = routed();
    let now = Instant::now();
    let (mut to_a, mut to_b) = (row("/hit", vec![], now, now), row("/hit", vec![], now, now));
    (to_a.output, to_b.output) = (TrackId(1001), TrackId(1002));
    let feed = feed(vec![to_a, to_b], vec![], now);
    let (rows, _) = table(&feed, &MonitorDevice::default(), &Baseline::new(), false);
    assert_eq!(
        rows.iter()
            .map(|row| (row.address.as_str(), output_name(&project, row.output)))
            .collect::<Vec<_>>(),
        [("/hit", "a".to_owned()), ("/hit", "b".to_owned())]
    );
    // The log names the Output of each message the same way.
    let (mut one, at) = message("/hit", now, Some(1));
    one.output = TrackId(1002);
    let lines = log(
        &self::feed(vec![], vec![(one, at)], now),
        &MonitorDevice::default(),
        None,
        0,
    );
    assert_eq!(output_name(&project, lines[0].output), "b");
    assert_eq!(
        output_name(&project, TrackId(404)),
        "",
        "a gone Output is blank"
    );
}

#[test]
fn the_output_column_shows_where_the_outputs_vary_and_nowhere_else() {
    let project = routed();
    let shows = |track: u64| shows_output(&project, TrackId(track));
    assert!(shows(10), "a Group's tracks route to different Outputs");
    assert!(shows(project.main.id.0), "Main sees every Output");
    assert!(
        !shows(1001),
        "an Output Monitor's column would hold one value"
    );
    assert!(!shows(1), "a track routed to one Output: constant");
    assert!(
        shows(2),
        "a track routed to two Outputs is two rows to tell apart"
    );
    assert!(
        !shows(3),
        "a track following its group's one Output: constant"
    );
    assert!(!shows(404), "an unknown track has no column");
}

#[test]
fn the_output_column_sits_after_the_address_and_only_when_shown() {
    assert_eq!(
        table_heads(false),
        ["Address", "Source", "Arguments", "msg/s", "Count", "Age"]
    );
    assert_eq!(
        table_heads(true),
        [
            "Address",
            "Output",
            "Source",
            "Arguments",
            "msg/s",
            "Count",
            "Age"
        ]
    );
    assert_eq!(log_heads(false), ["Time", "Address", "Source", "Arguments"]);
    assert_eq!(
        log_heads(true),
        ["Time", "Address", "Output", "Source", "Arguments"]
    );
}

#[test]
fn log_time_is_hours_minutes_seconds_and_milliseconds_in_local_time() {
    // 1_000_000_123 ms after the epoch is 1970-01-12 13:46:40.123 UTC.
    let at = UNIX_EPOCH + Duration::from_millis(1_000_000_123);
    assert_eq!(clock_text(at, 0), "13:46:40.123");
    assert_eq!(
        clock_text(at, 11 * 3600),
        "00:46:40.123",
        "wraps past midnight"
    );
    assert_eq!(
        clock_text(at, -14 * 3600),
        "23:46:40.123",
        "wraps before it"
    );
}

#[test]
fn the_drop_readout_appears_only_after_drops_since_the_view_opened_or_cleared() {
    let now = Instant::now();
    let mut feed = feed(vec![], vec![], now);
    assert_eq!(dropped(&feed, 0), None);
    feed.dropped = 5;
    assert_eq!(
        dropped(&feed, 5),
        None,
        "drops before this view are not its own"
    );
    feed.dropped = 9;
    assert_eq!(dropped(&feed, 5), Some(4));
    assert_eq!(dropped(&feed, 9), None, "Clear starts the count again");
}

#[test]
fn the_view_and_the_filter_are_stored_settings_changed_by_edits() {
    let (mut app, id) = app();
    let revision = app.project_revision();
    act(&mut app, Action::Filter(id, "kick".into()));
    act(&mut app, Action::Submit(id));
    act(&mut app, Action::View(id, MonitorView::Log));
    assert_eq!(app.project_revision(), revision + 2);
    assert_eq!(
        settings(&app, id),
        MonitorDevice {
            view: MonitorView::Log,
            filter: "kick".into(),
            paused: false,
        }
    );
    act(&mut app, Action::Filter(id, "kick".into()));
    act(&mut app, Action::Submit(id));
    assert_eq!(app.project_revision(), revision + 2, "no change, no edit");
}

#[test]
fn pause_is_a_stored_setting_on_the_undo_stack() {
    let (mut app, id) = app();
    // The Monitor was added in an earlier click: the press that pauses starts a step of its own.
    crate::gesture_steps::boundary(&mut app);
    let revision = app.project_revision();
    act(&mut app, Action::Pause(id));
    assert!(settings(&app, id).paused);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    // ⌘Z takes the pause back, and the face reads again.
    let _ = crate::undo::update(&mut app, crate::undo::Step::Undo);
    assert!(
        app.project().device(id).is_some(),
        "undo took the Pause, not the device"
    );
    assert!(!settings(&app, id).paused);
    let _ = crate::undo::update(&mut app, crate::undo::Step::Redo);
    assert!(settings(&app, id).paused, "redo pauses again");
    // A paused Monitor stays paused wherever the set goes: its face reads the stored setting.
    app.monitors.entry(id).feed = feed(
        vec![row("/a", vec![], Instant::now(), Instant::now())],
        vec![],
        Instant::now(),
    );
    send(&mut app, Message::Tick);
    assert_eq!(app.monitors.get(id).unwrap().feed.rows.len(), 1, "frozen");
}

#[test]
fn pause_freezes_this_view_and_unpausing_reads_again() {
    let (mut app, id) = app();
    let now = Instant::now();
    // Pressing Pause reads once, so the view freezes as it is then.
    act(&mut app, Action::Pause(id));
    app.monitors.entry(id).feed = feed(vec![row("/a", vec![], now, now)], vec![], now);
    send(&mut app, Message::Tick);
    assert_eq!(app.monitors.get(id).unwrap().feed.rows.len(), 1, "frozen");
    act(&mut app, Action::Pause(id));
    send(&mut app, Message::Tick);
    assert!(
        app.monitors.get(id).unwrap().feed.rows.is_empty(),
        "reads the engine again"
    );
}

#[test]
fn an_off_monitor_keeps_its_last_view_and_turning_it_on_reads_again() {
    let (mut app, id) = app();
    let now = Instant::now();
    app.monitors.entry(id).feed = feed(vec![row("/a", vec![], now, now)], vec![], now);
    let off = |app: &mut App, active| {
        crate::edit_actions::run_edit(
            app,
            Command::Edit(ProjectEdit::SetDevicesActive {
                devices: vec![id],
                active,
            }),
        );
    };
    off(&mut app, false);
    send(&mut app, Message::Tick);
    assert_eq!(app.monitors.get(id).unwrap().feed.rows.len(), 1, "frozen");
    // A new filter or view doesn't read an off Monitor either.
    act(&mut app, Action::View(id, MonitorView::Log));
    assert_eq!(
        app.monitors.get(id).unwrap().feed.rows.len(),
        1,
        "still frozen"
    );
    off(&mut app, true);
    send(&mut app, Message::Tick);
    assert!(
        app.monitors.get(id).unwrap().feed.rows.is_empty(),
        "reads the engine again"
    );
}

#[test]
fn an_envelope_turns_the_monitor_off_and_its_switch_overrides_the_envelope() {
    // Device On is a parameter (decided 2026-12-10): the switch shows it as playback has it,
    // with the automation LED, and an off Monitor reads nothing. A click sets it as shown
    // flipped, overriding the envelope, so the Monitor reads again. (A Tick would replace the
    // snapshot with the idle engine's, so the reads here are the poll's, under the snapshot.)
    use qtable_engine::scheduler::{AutomationState, AutomationValue};
    let (mut app, id) = app();
    let now = Instant::now();
    app.monitors.entry(id).feed = feed(vec![row("/a", vec![], now, now)], vec![], now);
    let track = app.project().tracks[0].id;
    let device = app.project().device(id).unwrap().1.clone();
    let field = crate::device_chain::device_on_field(track, &device);
    app.snapshot.automation = vec![AutomationValue {
        field: field.clone(),
        value: 0.0,
        state: AutomationState::Following,
        clip: None,
    }];
    let shown = |app: &App| {
        let device = app.project().device(id).unwrap().1;
        crate::device_chain::shown_on(app, device)
    };
    assert!(device.active, "stored on");
    assert!(!shown(&app), "the envelope has it off");
    assert_eq!(
        crate::parameter_gesture::mark(crate::parameter_gesture::automation_state(&app, &field)),
        Some(crate::control::automation_mark::Mark::Following),
        "the switch wears the LED"
    );
    super::poll(&mut app);
    assert_eq!(app.monitors.get(id).unwrap().feed.rows.len(), 1, "frozen");
    let _ = crate::update::update(
        &mut app,
        Message::Device(crate::device_chain::Action::Toggle(id)),
    );
    assert!(app.project().device(id).unwrap().1.active);
    assert!(shown(&app), "the click turned it on as shown");
    super::poll(&mut app);
    assert!(
        app.monitors.get(id).unwrap().feed.rows.is_empty(),
        "reads the engine again"
    );
}

#[test]
fn a_tick_reads_each_monitor_on_the_shown_track_and_forgets_deleted_ones() {
    let (mut app, id) = app();
    assert!(app.monitors.get(id).is_none());
    send(&mut app, Message::Tick);
    assert!(app.monitors.get(id).is_some());
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::RemoveDevices { devices: vec![id] }),
    );
    super::super::reconcile(&mut app);
    send(&mut app, Message::Tick);
    assert!(app.monitors.get(id).is_none());
}

#[test]
fn clear_hides_what_this_view_showed_counts_again_and_leaves_the_engines_log_alone() {
    let (mut app, id) = app();
    let now = Instant::now();
    app.monitors.entry(id).feed = feed(vec![counted_row("/a", 4000, now)], vec![], now);
    app.monitors.entry(id).feed.dropped = 4;
    let revision = app.project_revision();
    act(&mut app, Action::Clear(id));
    let shown = |app: &App| {
        let watch = app.monitors.get(id).unwrap();
        table(
            &watch.feed,
            &MonitorDevice::default(),
            &watch.baseline,
            false,
        )
        .0
    };
    assert!(shown(&app).is_empty());
    let watch = app.monitors.get(id).unwrap();
    assert_eq!(dropped(&watch.feed, watch.drops_from), None);
    assert_eq!(app.project_revision(), revision, "nothing stored changes");

    // The row sends again: it counts from the clear, 1 and not its lifetime 4001.
    app.monitors.entry(id).feed = feed(vec![counted_row("/a", 4001, now)], vec![], now);
    let rows = shown(&app);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].count, 1);
}

#[test]
fn clear_on_one_monitor_leaves_another_monitors_rows() {
    let (mut app, first) = app();
    let track = app.project().tracks[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let ids: Vec<DeviceId> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .filter(|device| matches!(device.kind, DeviceKind::Monitor(_)))
        .map(|device| device.id)
        .collect();
    let second = *ids.iter().find(|id| **id != first).unwrap();
    super::super::reconcile(&mut app);
    let now = Instant::now();
    for id in [first, second] {
        app.monitors.entry(id).feed = feed(vec![counted_row("/a", 5, now)], vec![], now);
    }
    act(&mut app, Action::Clear(first));
    let rows = |id| {
        let watch = app.monitors.get(id).unwrap();
        table(
            &watch.feed,
            &MonitorDevice::default(),
            &watch.baseline,
            false,
        )
        .0
    };
    assert!(rows(first).is_empty());
    assert_eq!(rows(second).len(), 1, "the other Monitor keeps its rows");
}

/// An app whose first track loops a clip of sixteenths to a real receiver, with an expanded
/// Monitor on it, playing.
fn playing() -> (App, DeviceId, qtable_test_support::TestReceiver) {
    use qtable_engine::model::{
        BeatTime, Clip, ClipId, Event, LIVE_CLIP_PALETTE, OscAddress, Project, Route, Scene,
        SceneFollowActions, SceneId, Tempo, Track,
    };
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let out = TrackId(1001);
    let mut track = Track::new(TrackId(1), "hits", 1);
    track.route = Route::single(out);
    let mut definitions = qtable_engine::model::Definitions::default();
    let definition = track.ensure_event(
        &mut definitions,
        OscAddress::Relative("/hit".into()),
        &[],
        || DeviceId(1),
    );
    let mut clip = Clip::new(ClipId(1), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.events = (0..16)
        .map(|step| Event {
            position: BeatTime(step * 240),
            definition: definition.clone().into(),
            arguments: vec![],
            variables: Default::default(),
            chance: Default::default(),
        })
        .collect();
    track.slots[0].clip = Some(clip);
    let project = Project {
        tempo: Tempo::new(240.0).unwrap(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        tracks: vec![track],
        outputs: vec![Track::new_output(
            out,
            "rx",
            "127.0.0.1",
            receiver.addr().port(),
        )],
        definitions,
        ..Project::default()
    };
    let mut app = App::new(Engine::new(project).unwrap(), "240".into(), None);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TrackId(1), false)),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track: TrackId(1),
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let id = app
        .project()
        .track(TrackId(1))
        .unwrap()
        .devices
        .last()
        .unwrap()
        .id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: true,
        }),
    );
    super::super::reconcile(&mut app);
    send(&mut app, Message::Tick);
    app.engine
        .execute(Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    app.engine.execute(Command::Play).unwrap();
    (app, id, receiver)
}

/// Tick until `done` holds of the Monitor's feed, or three seconds pass.
fn tick_until(app: &mut App, id: DeviceId, done: impl Fn(&Feed) -> bool) {
    let by = Instant::now() + Duration::from_secs(3);
    while Instant::now() < by {
        send(app, Message::Tick);
        if app.monitors.get(id).is_some_and(|watch| done(&watch.feed)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_row_resending_one_value_fades_while_a_new_value_lights_it_again() {
    let (mut app, id, _receiver) = playing();
    // The clip sends `/hit` with no arguments every sixteenth: one value, over and over.
    tick_until(&mut app, id, |feed| {
        feed.rows.iter().any(|row| row.count >= 3)
    });
    let lit = |app: &App| {
        let watch = app.monitors.get(id).unwrap();
        table(
            &watch.feed,
            &MonitorDevice::default(),
            &watch.baseline,
            false,
        )
        .0[0]
            .level
    };
    assert!(lit(&app) > 0.0, "a new row is lit");
    std::thread::sleep(FADE_WINDOW + Duration::from_millis(100));
    send(&mut app, Message::Tick);
    let watch = app.monitors.get(id).unwrap();
    assert!(
        watch.feed.rows[0].last_seen.elapsed() < FADE_WINDOW,
        "still sending: {:?}",
        watch.feed.rows[0].last_seen.elapsed()
    );
    assert_eq!(lit(&app), 0.0, "but nothing changed, so it is not lit");
    app.engine.execute(Command::Stop).unwrap();
}

#[test]
fn pausing_in_table_then_switching_to_log_shows_the_frozen_log() {
    let (mut app, id, _receiver) = playing();
    tick_until(&mut app, id, |feed| {
        feed.rows.iter().any(|row| row.count >= 2)
    });
    assert_eq!(settings(&app, id).view, MonitorView::Table);
    act(&mut app, Action::Pause(id));
    let frozen = app.monitors.get(id).unwrap().feed.log.len();
    assert!(frozen > 0, "pausing read the log too");

    act(&mut app, Action::View(id, MonitorView::Log));
    std::thread::sleep(Duration::from_millis(100));
    send(&mut app, Message::Tick);
    let watch = app.monitors.get(id).unwrap();
    assert_eq!(watch.feed.log.len(), frozen, "frozen at the pause");
    let lines = log(&watch.feed, &settings(&app, id), None, 0);
    assert_eq!(lines.len(), frozen, "the Log view shows those lines");
    app.engine.execute(Command::Stop).unwrap();
}

#[test]
fn widths_follow_the_fold() {
    let (app, id) = app();
    let device = app.project().device(id).unwrap().1.clone();
    assert_eq!(
        super::super::face::width(&device, &app.project().definitions),
        detail::MONITOR_WIDTH
    );
    let collapsed = Device {
        expanded: false,
        ..device
    };
    assert_eq!(
        super::super::face::width(&collapsed, &app.project().definitions),
        detail::MONITOR_COLLAPSED_WIDTH
    );
}

/// Every laid-out box of the Monitor's expanded face, in absolute coordinates.
fn face_boxes(app: &App, id: DeviceId, size: Size) -> Vec<Rectangle> {
    fn walk(node: &layout::Node, at: Point, out: &mut Vec<Rectangle>) {
        let bounds = node.bounds();
        let origin = Point::new(at.x + bounds.x, at.y + bounds.y);
        out.push(Rectangle::new(origin, bounds.size()));
        for child in node.children() {
            walk(child, origin, out);
        }
    }
    let device = app.project().device(id).unwrap().1;
    let mut element = view(app, device, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let mut out = Vec::new();
    walk(&node, Point::ORIGIN, &mut out);
    out
}

#[test]
fn a_rate_that_rounds_to_zero_never_prints_a_minus_sign() {
    assert_eq!(rate_text(-0.0), "0 msg/s");
    assert_eq!(rate_text(-0.3), "0 msg/s");
    assert_eq!(rate_text(0.0), "0 msg/s");
    assert_eq!(rate_text(12.4), "12 msg/s");
    assert_eq!(rate_text(-3.0), "-3 msg/s");
}

#[test]
fn the_cell_sits_in_a_4_pt_inset_and_clear_ends_3_pt_inside_its_edge() {
    let (app, id) = app();
    let size = Size::new(detail::MONITOR_WIDTH, detail::DEVICE_BODY_HEIGHT);
    let boxes = face_boxes(&app, id, size);
    let inset = detail::DEVICE_BODY_INSET;
    let cell = boxes
        .iter()
        .find(|b| b.width == detail::MONITOR_WIDTH - 2.0 * inset)
        .expect("the cell, 4 pt in from each side");
    assert_eq!((cell.x, cell.y), (inset, inset));
    assert_eq!(cell.y + cell.height, size.height - inset);
    let clear = boxes
        .iter()
        .find(|b| {
            b.width == detail::MONITOR_CLEAR_WIDTH && b.height == detail::MONITOR_CONTROL_HEIGHT
        })
        .expect("the Clear button");
    assert_eq!(
        clear.x + clear.width,
        cell.x + cell.width - detail::DEVICE_CELL_EDGE - detail::DEVICE_CELL_PADDING,
        "3 pt inside the cell's inner edge"
    );
}

#[test]
fn table_and_log_are_view_tabs_that_abut_and_the_heads_sit_over_a_group_rule() {
    let (app, id) = app();
    let size = Size::new(detail::MONITOR_WIDTH, detail::DEVICE_BODY_HEIGHT);
    let boxes = face_boxes(&app, id, size);
    let tab = |width: f32| {
        boxes
            .iter()
            .find(|b| b.width == width && b.height == detail::MONITOR_CONTROL_HEIGHT)
            .unwrap()
    };
    let (table, log) = (
        tab(detail::MONITOR_TABLE_WIDTH),
        tab(detail::MONITOR_LOG_WIDTH),
    );
    assert_eq!(table.x + table.width + 1.0, log.x, "tabs sit 1 pt apart");
    // The head row is 12 pt tall under the strip; a 1 pt rule follows it across the body.
    let inset = detail::DEVICE_BODY_INSET;
    let heads_top =
        inset + detail::DEVICE_CELL_EDGE + detail::DEVICE_CELL_STRIP + detail::DEVICE_ROW_GAP;
    assert!(
        boxes.iter().any(|b| b.height == detail::DEVICE_CELL_EDGE
            && b.y == heads_top + detail::DEVICE_HEADING_ROW
            && b.width > 400.0),
        "a rule under the column heads: {boxes:?}"
    );
}

#[test]
fn the_tabs_pause_and_clear_share_their_top_and_bottom_edges() {
    let (app, id) = app();
    let size = Size::new(detail::MONITOR_WIDTH, detail::DEVICE_BODY_HEIGHT);
    let boxes = face_boxes(&app, id, size);
    let find = |width: f32| {
        *boxes
            .iter()
            .find(|b| b.width == width && b.height == detail::MONITOR_CONTROL_HEIGHT)
            .unwrap_or_else(|| panic!("a {width} pt strip control in {boxes:?}"))
    };
    let controls = [
        find(detail::MONITOR_TABLE_WIDTH),
        find(detail::MONITOR_LOG_WIDTH),
        find(detail::MONITOR_PAUSE_WIDTH),
        find(detail::MONITOR_CLEAR_WIDTH),
    ];
    for control in controls {
        assert_eq!(
            (control.y, control.height),
            (controls[0].y, controls[0].height),
            "{controls:?}"
        );
    }
}

/// Click into the filter field of the Monitor `id`, then send `events` to it: the real text
/// input, since the capture hooks would skip the field. Returns what the field published.
fn through_field(app: &App, id: DeviceId, events: Vec<Event>) -> Vec<Message> {
    let device = app.project().device(id).unwrap().1;
    let mut element = view(app, device, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(detail::MONITOR_WIDTH, 169.0);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let viewport = Rectangle::with_size(size);
    // The filter sits between the Table/Log switch and Pause, in the title strip.
    let cursor = mouse::Cursor::Available(Point::new(180.0, 13.0));
    let mut published = Vec::new();
    for event in std::iter::once(Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    )))
    .chain(events)
    {
        let mut shell = Shell::new(&mut published);
        element.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&node),
            cursor,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &viewport,
        );
    }
    published
}

fn key_event(key: keyboard::Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        modified_key: key.clone(),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        key,
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::default(),
        text: text.map(Into::into),
        repeat: false,
    })
}

/// Type `text` into the filter, one key at a time, delivering what the field publishes to the
/// app as the runtime would.
fn type_filter(app: &mut App, id: DeviceId, text: &str) {
    for ch in text.chars() {
        let key = keyboard::Key::Character(ch.to_string().into());
        let published = through_field(app, id, vec![key_event(key, Some(&ch.to_string()))]);
        for message in published {
            send(app, message);
        }
    }
}

fn press_enter(app: &mut App, id: DeviceId) {
    let published = through_field(
        app,
        id,
        vec![key_event(
            keyboard::Key::Named(keyboard::key::Named::Enter),
            None,
        )],
    );
    assert!(
        published.iter().any(|message| matches!(
            message,
            Message::Device(ChainAction::Monitor(Action::Submit(device))) if *device == id
        )),
        "{published:?}"
    );
    for message in published {
        send(app, message);
    }
}

#[test]
fn typing_in_the_filter_field_publishes_the_text_as_a_filter_draft() {
    let (app, id) = app();
    let published = through_field(
        &app,
        id,
        vec![key_event(keyboard::Key::Character("k".into()), Some("k"))],
    );
    assert!(
        published.iter().any(|message| matches!(
            message,
            Message::Device(ChainAction::Monitor(Action::Filter(device, text)))
                if *device == id && text == "k"
        )),
        "{published:?}"
    );
}

#[test]
fn typing_a_filter_is_a_draft_and_enter_lands_one_edit_and_one_undo_step() {
    let (mut app, id) = app();
    // The setup's edits are a step of their own.
    crate::gesture_steps::boundary(&mut app);
    let revision = app.project_revision();
    type_filter(&mut app, id, "/stage/kick");
    assert_eq!(app.project_revision(), revision, "no edit per keystroke");
    assert_eq!(settings(&app, id).filter, "", "the stored filter waits");
    assert_eq!(
        app.drafts.values.get(&DraftKey::Monitor(id)),
        Some(&"/stage/kick".to_owned())
    );
    assert_eq!(app.pending_field, Some(DraftKey::Monitor(id)));

    press_enter(&mut app, id);
    assert_eq!(app.project_revision(), revision + 1, "one edit");
    assert_eq!(settings(&app, id).filter, "/stage/kick");
    assert!(!app.drafts.values.contains_key(&DraftKey::Monitor(id)));

    // One undo removes the whole filter, not a letter of it.
    app.engine.execute(Command::Undo).unwrap();
    assert_eq!(settings(&app, id).filter, "");
}

#[test]
fn the_face_filters_by_the_draft_before_it_lands() {
    let (mut app, id) = app();
    let now = Instant::now();
    app.monitors.entry(id).feed = feed(
        vec![
            row("/stage/kick", vec![], now, now),
            row("/stage/snare", vec![], now, now),
        ],
        vec![],
        now,
    );
    type_filter(&mut app, id, "snare");
    let stored = settings(&app, id);
    assert_eq!(filter_text(&app, id, &stored.filter), "snare");
    let shown = MonitorDevice {
        filter: filter_text(&app, id, &stored.filter).to_owned(),
        ..stored
    };
    let watch = app.monitors.get(id).unwrap();
    let rows = table(&watch.feed, &shown, &watch.baseline, false).0;
    assert_eq!(
        rows.iter().map(|r| r.address.as_str()).collect::<Vec<_>>(),
        ["/stage/snare"]
    );
}

#[test]
fn a_short_pause_in_typing_lands_the_filter_and_a_burst_does_not() {
    let (mut app, id) = app();
    let revision = app.project_revision();
    type_filter(&mut app, id, "ki");
    send(&mut app, Message::Tick);
    assert_eq!(app.project_revision(), revision, "still typing");

    app.monitors.entry(id).typed = Some(Instant::now() - FILTER_PAUSE);
    send(&mut app, Message::Tick);
    assert_eq!(
        app.project_revision(),
        revision + 1,
        "one edit after the pause"
    );
    assert_eq!(settings(&app, id).filter, "ki");
    assert_eq!(app.pending_field, None);
}

#[test]
fn focus_leaving_the_filter_lands_it() {
    let (mut app, id) = app();
    let revision = app.project_revision();
    type_filter(&mut app, id, "ki");
    let key = DraftKey::Monitor(id);
    let generation = app.project_generation;
    send(
        &mut app,
        Message::FieldFocusChecked(key, "ki".into(), generation, false),
    );
    assert_eq!(app.project_revision(), revision + 1);
    assert_eq!(settings(&app, id).filter, "ki");
}

#[test]
fn a_playing_monitors_rows_and_log_name_the_clip_that_sent() {
    let (mut app, id, _receiver) = playing();
    tick_until(&mut app, id, |feed| {
        feed.rows.iter().any(|row| row.count >= 2) && !feed.log.is_empty()
    });
    // The clip hits the Surface's event, so the source names the Surface (DeviceId(1)) as well.
    let clip = Source::hit(
        TrackId(1),
        qtable_engine::model::ClipId(1),
        0,
        Some(DeviceId(1)),
    );
    let watch = app.monitors.get(id).unwrap();
    let shown = settings(&app, id);
    let (rows, _) = table(&watch.feed, &shown, &watch.baseline, false);
    assert_eq!(rows[0].source, clip);
    let lines = log(&watch.feed, &shown, None, 0);
    assert!(lines.iter().all(|line| line.source == clip));
    // Named from the project at draw time: the clip's own name, on the Monitor's own track.
    assert_eq!(
        monitor_names(&app, app.project().device(id).unwrap().1).name(clip),
        "clip hits"
    );
    app.engine.execute(Command::Stop).unwrap();
}

// ---- reveal ----

/// Every source a left click anywhere on the Monitor's face reveals: it presses at a grid of
/// points over the face and collects the reveal messages the rows publish.
fn revealed_by_clicks(app: &App, id: DeviceId) -> Vec<Source> {
    let device = app.project().device(id).unwrap().1;
    let mut element = view(app, device, View::Track);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(detail::MONITOR_WIDTH, 169.0);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let viewport = Rectangle::with_size(size);
    let mut published = Vec::new();
    for y in (30..160).step_by(3) {
        for x in [60.0, 300.0] {
            let cursor = mouse::Cursor::Available(Point::new(x, y as f32));
            let mut shell = Shell::new(&mut published);
            element.as_widget_mut().update(
                &mut tree,
                &Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Layout::new(&node),
                cursor,
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &viewport,
            );
        }
    }
    let mut sources: Vec<Source> = published
        .into_iter()
        .filter_map(|message| match message {
            Message::Device(ChainAction::RevealSource(source)) => Some(source),
            _ => None,
        })
        .collect();
    sources.dedup();
    sources
}

/// A Monitor on a track that holds a clip, showing one row and one log line each from the clip,
/// from a clip that has gone and from an Output's own send. Returns the clip's source.
fn app_with_sources(view: MonitorView) -> (App, DeviceId, Source) {
    let (mut app, id) = app();
    let track = app.project().tracks[0].id;
    send(
        &mut app,
        Message::Grid(crate::grid::Action::CreateClip(track, 0)),
    );
    let clip = app.project().track(track).unwrap().slots[0]
        .clip
        .as_ref()
        .unwrap()
        .id;
    let live = Source::clip(track, clip, 0);
    let gone = Source::clip(track, qtable_engine::model::ClipId(9999), 0);
    let output = Source::Output(TrackId(1));
    let now = Instant::now();
    let with = |address: &str, source: Source| {
        let mut row = row(address, vec![], now, now);
        row.source = source;
        let (mut sent, wall) = message(address, now, None);
        sent.source = source;
        (row, (sent, wall))
    };
    let (rows, log): (Vec<_>, Vec<_>) = [
        with("/live", live),
        with("/gone", gone),
        with("/output", output),
    ]
    .into_iter()
    .unzip();
    // Switching the view reads the engine's log afresh, so set the feed after it.
    act(&mut app, Action::View(id, view));
    app.monitors.entry(id).feed = feed(rows, log, now);
    app.selection.clip = None;
    (app, id, live)
}

#[test]
fn clicking_a_table_row_reveals_its_source_but_a_gone_or_output_source_does_nothing() {
    let (app, id, live) = app_with_sources(MonitorView::Table);
    assert_eq!(revealed_by_clicks(&app, id), vec![live]);
}

#[test]
fn clicking_a_log_line_reveals_its_source_but_a_gone_or_output_source_does_nothing() {
    let (app, id, live) = app_with_sources(MonitorView::Log);
    assert_eq!(revealed_by_clicks(&app, id), vec![live]);
}

#[test]
fn revealing_from_the_monitor_leaves_the_monitor_open() {
    let (mut app, id, live) = app_with_sources(MonitorView::Table);
    send(&mut app, Message::Device(ChainAction::RevealSource(live)));
    assert!(app.selection.clip.is_some(), "the clip was revealed");
    let device = app.project().device(id).unwrap().1;
    assert!(
        device.expanded && device.active,
        "the Monitor still stands open"
    );
}

/// A block's hit shows in the Monitor as one row per message, as any message does: in line
/// order, sent together, its comment sending nothing (expression language review, E.5).
#[test]
fn a_blocks_hit_lists_each_of_its_messages_in_the_monitor() {
    use qtable_engine::model::{
        BeatTime, Clip, ClipId, Event, HitRef, LIVE_CLIP_PALETTE, Lane, MessageBlock, MessageKey,
        MessageLane, Project, Route, Scene, SceneFollowActions, SceneId, Tempo, Track,
    };
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let out = TrackId(1001);
    let mut track = Track::new(TrackId(1), "cues", 1);
    track.route = Route::single(out);
    let key = MessageKey("m1".into());
    let mut clip = Clip::new(ClipId(1), "cues", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Message(MessageLane {
        key: key.clone(),
        block: MessageBlock::parse("/cue/go 1\n-- then log it\n/log 1\n/fade 0.5").unwrap(),
    }));
    clip.events = vec![Event {
        position: BeatTime(0),
        definition: HitRef::Message(key),
        arguments: vec![],
        variables: Default::default(),
        chance: Default::default(),
    }];
    track.slots[0].clip = Some(clip);
    let project = Project {
        tempo: Tempo::new(120.0).unwrap(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        tracks: vec![track],
        outputs: vec![Track::new_output(
            out,
            "rx",
            "127.0.0.1",
            receiver.addr().port(),
        )],
        ..Project::default()
    };
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    send(
        &mut app,
        Message::Grid(crate::grid::Action::SelectTrack(TrackId(1), false)),
    );
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::AddDevice {
            track: TrackId(1),
            kind: NewDevice::Monitor,
            at: None,
        }),
    );
    let id = app.project().track(TrackId(1)).unwrap().devices[0].id;
    crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::SetDeviceExpanded {
            device: id,
            expanded: true,
        }),
    );
    super::super::reconcile(&mut app);
    act(&mut app, Action::View(id, MonitorView::Log));
    send(&mut app, Message::Tick);
    app.engine
        .execute(Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    app.engine.execute(Command::Play).unwrap();
    tick_until(&mut app, id, |feed| {
        feed.log.len() >= 3 && feed.rows.len() >= 3
    });
    app.engine.execute(Command::Stop).unwrap();
    let watch = app.monitors.get(id).unwrap();
    // The log is newest first: the hit's first three messages, oldest last.
    let first_hit: Vec<_> = watch.feed.log.iter().rev().take(3).collect();
    assert_eq!(
        first_hit
            .iter()
            .map(|(m, _)| (m.address.as_str(), m.args.clone()))
            .collect::<Vec<_>>(),
        [
            ("/cue/go", vec![OscType::Int(1)]),
            ("/log", vec![OscType::Int(1)]),
            ("/fade", vec![OscType::Float(0.5)]),
        ],
        "one row per message line, in line order"
    );
    let spread = first_hit[2].0.at.duration_since(first_hit[0].0.at);
    assert!(
        spread < Duration::from_millis(5),
        "sent together: {spread:?}"
    );
    let mut addresses: Vec<_> = watch.feed.rows.iter().map(|r| r.address.as_str()).collect();
    addresses.sort_unstable();
    assert_eq!(addresses, ["/cue/go", "/fade", "/log"], "a table row each");
}
