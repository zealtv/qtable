use super::*;
use crate::focus::Focus;
use crate::messages::Message;
use crate::sidebar;
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::{Event, Point, Rectangle, mouse};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use qtable_engine::model::{Event as Hit, *};
use qtable_engine::sent::{AddressRow, MessageKind, OscType, SentMessage};
use qtable_engine::source::Source;
use std::time::{Duration, UNIX_EPOCH};

const KITE: TrackId = TrackId(1);
const LEAD: TrackId = TrackId(2);
const CHOIR: TrackId = TrackId(10);
const RX: TrackId = TrackId(1001);

fn send(app: &mut App, message: Message) {
    let _ = crate::update::update(app, message);
}

fn act(app: &mut App, action: Action) {
    send(app, msg(action));
}

fn select(app: &mut App, action: crate::grid::Action) {
    send(app, Message::Grid(action));
    // A press in the grid gives the grid the keys.
    send(app, Message::SetFocus(Focus::Grid));
}

fn select_track(app: &mut App, track: TrackId) {
    select(app, crate::grid::Action::SelectTrack(track, false));
}

/// Two tracks, each with a looping clip that hits `/<name>/hit` sixteen times a second at 240
/// bpm, and a third in a group, all to one Output, with a second Output beside it.
fn project(port: u16) -> Project {
    let mut project = Project {
        tempo: Tempo::new(240.0).unwrap(),
        scenes: vec![Scene {
            id: SceneId(1),
            name: "scene".into(),
            follow_actions: SceneFollowActions::default(),
            tempo: None,
            time_signature: None,
        }],
        outputs: vec![
            Track::new_output(RX, "bopOS", "127.0.0.1", port),
            Track::new_output(TrackId(1002), "other", "127.0.0.1", 9),
        ],
        ..Project::default()
    };
    for (id, name) in [(1, "Kite 1"), (2, "Lead"), (3, "Alto")] {
        let mut track = Track::new(TrackId(id), name, 1);
        track.route = Route::single(RX);
        let address = format!("/{}/hit", name.to_lowercase().replace(' ', ""));
        let definition = track.ensure_event(
            &mut project.definitions,
            OscAddress::Relative(address),
            &[],
            || DeviceId(id),
        );
        let mut clip = Clip::new(ClipId(id), "hits", BeatTime(3840), LIVE_CLIP_PALETTE[0]).unwrap();
        clip.events = (0..16)
            .map(|step| Hit {
                position: BeatTime(step * 240),
                definition: definition.clone().into(),
                arguments: vec![],
                variables: Default::default(),
                chance: Default::default(),
            })
            .collect();
        track.slots[0].clip = Some(clip);
        project.tracks.push(track);
    }
    let mut group = Track::new_group(CHOIR, "Choir", 1);
    group.route = Route::single(RX);
    project.insert_group(group, &[TrackId(3)]);
    project.validate().unwrap();
    project
}

fn app_on(port: u16) -> App {
    let mut app = App::new(Engine::new(project(port)).unwrap(), "240".into(), None);
    select_track(&mut app, KITE);
    app
}

/// The view shown on Kite 1, nothing playing.
fn app() -> App {
    let mut app = app_on(9);
    show(&mut app);
    app
}

fn show(app: &mut App) {
    send(
        app,
        Message::Sidebar(sidebar::Action::Show(ColumnView::Monitor)),
    );
}

fn playing() -> (App, qtable_test_support::TestReceiver) {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let mut app = app_on(receiver.addr().port());
    show(&mut app);
    send(&mut app, Message::Tick);
    for track in [KITE, LEAD, TrackId(3)] {
        app.engine
            .execute(Command::LaunchClip { track, slot: 0 })
            .unwrap();
    }
    app.engine.execute(Command::Play).unwrap();
    // The first launch starts the transport, so the other two wait for the next bar.
    let sent = |app: &App| app.engine.sent_table(&SentScope::All, Instant::now()).len();
    assert!(tick_until(&mut app, |app| sent(app) == 3), "all three play");
    (app, receiver)
}

/// Tick until `done`, at most three seconds; whether it came.
fn tick_until(app: &mut App, done: impl Fn(&App) -> bool) -> bool {
    let by = Instant::now() + Duration::from_secs(3);
    while Instant::now() < by {
        send(app, Message::Tick);
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

fn addresses(app: &App) -> Vec<&str> {
    let feed = &app.sidebar.monitor.watch.feed;
    feed.rows.iter().map(|row| row.address.as_str()).collect()
}

fn shown(app: &App) -> Followed {
    app.sidebar.monitor.shown(app)
}

fn line(app: &App) -> String {
    name(app.project(), &shown(app))
}

fn add_device(app: &mut App, track: TrackId, kind: NewDevice) -> DeviceId {
    let before: Vec<_> = app
        .project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .collect();
    let edit = ProjectEdit::AddDevice {
        track,
        kind,
        at: None,
    };
    assert!(crate::edit_actions::run_edit(app, Command::Edit(edit)));
    app.project()
        .track(track)
        .unwrap()
        .devices
        .iter()
        .map(|d| d.id)
        .find(|id| !before.contains(id))
        .unwrap()
}

/// A click on a device's title in Device View, which has the keys from then on.
fn select_device(app: &mut App, device: DeviceId) {
    crate::detail_switch::focus(app, crate::detail_switch::View::Devices);
    send(
        app,
        Message::Device(crate::device_chain::Action::Select(device)),
    );
}

/// A Delivery sends nothing of its own: what left through it is what its track sent before it.
#[test]
fn a_selected_delivery_shows_what_left_through_it() {
    let mut app = app();
    let device = add_device(&mut app, KITE, NewDevice::Delivery);
    select_device(&mut app, device);
    assert_eq!(line(&app), "Kite 1 \u{203a} Delivery");
    let wanted = SentScope::Upstream {
        track: KITE,
        leave_out: vec![device],
    };
    assert_eq!(scope(app.project(), &shown(&app)), Some(wanted));
}

#[test]
fn it_follows_what_is_selected() {
    let mut app = app();
    let tracks = |ids: &[TrackId]| SentScope::Tracks(ids.to_vec());
    let check = |app: &App, what: &str, words: &str, wanted: SentScope| {
        assert_eq!(line(app), words, "{what}");
        assert_eq!(scope(app.project(), &shown(app)), Some(wanted), "{what}");
    };
    check(&app, "track", "Kite 1", tracks(&[KITE]));
    select(&mut app, crate::grid::Action::Select(LEAD, 0));
    check(&app, "clip", "Lead", tracks(&[LEAD]));
    select_track(&mut app, KITE);
    select(&mut app, crate::grid::Action::SelectTrack(LEAD, true));
    check(&app, "several", "Kite 1 + 1 more", tracks(&[KITE, LEAD]));
    select(&mut app, crate::grid::Action::SelectGroup(CHOIR, false));
    check(&app, "group", "Choir (group)", tracks(&[TrackId(3)]));
    use crate::selection::ColumnOwner;
    let column = |id| crate::grid::Action::SelectColumn(ColumnOwner::Track(id), None);
    select(&mut app, column(RX));
    check(&app, "output", "\u{2192} bopOS", SentScope::Output(RX));
    let main = app.project().main.id;
    select(&mut app, column(main));
    check(&app, "Main", "Everything", SentScope::All);
    select_track(&mut app, KITE);
    select(&mut app, crate::grid::Action::SelectScene(SceneId(1)));
    check(&app, "scene", "Everything", SentScope::All);
    app.selection = Default::default();
    check(&app, "nothing", "Everything", SentScope::All);

    select_track(&mut app, KITE);
    let particles = add_device(&mut app, KITE, NewDevice::Particles);
    let monitor = add_device(&mut app, KITE, NewDevice::Monitor);
    let device_name = |app: &App, id| app.project().device(id).unwrap().1.name.clone();
    select_device(&mut app, particles);
    let words = format!("Kite 1 \u{203a} {}", device_name(&app, particles));
    let wanted = SentScope::Devices {
        track: KITE,
        devices: vec![particles],
    };
    check(&app, "device", &words, wanted);
    select_device(&mut app, monitor);
    let words = format!("Kite 1 \u{203a} {}", device_name(&app, monitor));
    let wanted = app.project().monitor_scope_of(monitor).unwrap();
    check(&app, "Monitor device", &words, wanted);
}

#[test]
fn a_header_click_widens_from_the_device_and_a_press_in_the_column_keeps_it() {
    let mut app = app();
    let particles = add_device(&mut app, KITE, NewDevice::Particles);
    select_device(&mut app, particles);
    let device = Followed::Devices {
        track: KITE,
        devices: vec![particles],
    };
    assert_eq!(shown(&app), device);
    // The column's own controls take the keys, and it stays on the device.
    send(&mut app, Message::SetFocus(Focus::Browser));
    act(&mut app, Action::View(MonitorView::Log));
    assert_eq!(shown(&app), device);
    // The device stays selected after a click on its own track's header, which asks for the track.
    select_track(&mut app, KITE);
    assert_eq!(app.selection.devices, [particles], "still selected");
    assert_eq!(shown(&app), Followed::Tracks(vec![KITE]));
}

#[test]
fn hold_keeps_its_subject_until_it_is_deleted() {
    let mut app = app();
    select(&mut app, crate::grid::Action::SelectGroup(CHOIR, false));
    act(&mut app, Action::Hold);
    select_track(&mut app, LEAD);
    assert_eq!(line(&app), "Choir (group)");
    // By identity: the group's new member is in it.
    let edit = ProjectEdit::PlaceTrack {
        track: LEAD,
        before: None,
        group: Some(CHOIR),
    };
    assert!(crate::edit_actions::run_edit(&mut app, Command::Edit(edit)));
    let Some(SentScope::Tracks(members)) = scope(app.project(), &shown(&app)) else {
        panic!("a group's tracks");
    };
    assert!(
        members.contains(&LEAD) && members.contains(&TrackId(3)),
        "{members:?}"
    );
    act(&mut app, Action::Hold);
    assert_eq!(line(&app), "Lead", "let go");
    act(&mut app, Action::Hold);
    select_track(&mut app, KITE);
    assert_eq!(line(&app), "Lead");
    assert!(crate::edit_actions::run_edit(
        &mut app,
        Command::Edit(ProjectEdit::RemoveTracks { tracks: vec![LEAD] }),
    ));
    send(&mut app, Message::Tick);
    assert!(app.sidebar.monitor.held.is_none(), "its track has gone");
    assert_eq!(line(&app), "Kite 1");
}

#[test]
fn the_tap_runs_only_while_the_view_shows() {
    let mut app = app();
    let held = |app: &App| app.sidebar.monitor.tap.is_some();
    assert!(held(&app));
    send(
        &mut app,
        Message::Sidebar(sidebar::Action::Show(ColumnView::Browser)),
    );
    assert!(!held(&app), "the Browser shows");
    show(&mut app);
    assert!(held(&app));
    let toggle = || Message::ToggleRegion(crate::chrome::Region::Browser);
    send(&mut app, toggle());
    assert!(!held(&app), "closed");
    send(&mut app, toggle());
    assert!(held(&app));
    app.map_mode.on = true;
    send(&mut app, Message::Tick);
    assert!(!held(&app), "Map Mode stands over it");
    app.map_mode.on = false;
    send(&mut app, Message::Tick);
    assert!(held(&app));
}

#[test]
fn hiding_the_view_stops_the_engine_logging() {
    let (mut app, _receiver) = playing();
    assert!(tick_until(&mut app, |app| !addresses(app).is_empty()));
    send(
        &mut app,
        Message::Sidebar(sidebar::Action::Show(ColumnView::Browser)),
    );
    assert!(
        app.sidebar.monitor.watch.feed.rows.is_empty(),
        "kept nothing"
    );
    let logged = |app: &App| {
        !app.engine
            .sent_table(&SentScope::All, Instant::now())
            .is_empty()
    };
    assert!(tick_until(&mut app, |app| !logged(app)), "the tap is off");
}

#[test]
fn a_tick_shows_what_the_subject_sent_and_nothing_else() {
    let (mut app, _receiver) = playing();
    assert!(tick_until(&mut app, |app| addresses(app) == ["/kite1/hit"]));
    let main = app.project().main.id;
    let everything =
        crate::grid::Action::SelectColumn(crate::selection::ColumnOwner::Track(main), None);
    select(&mut app, everything);
    assert!(tick_until(&mut app, |app| addresses(app).len() == 3));
    select(&mut app, crate::grid::Action::SelectGroup(CHOIR, false));
    // At once, without a tick: the engine has logged it all along.
    assert_eq!(addresses(&app), ["/alto/hit"]);
    act(&mut app, Action::View(MonitorView::Log));
    assert!(tick_until(&mut app, |app| {
        let log = &app.sidebar.monitor.watch.feed.log;
        log.len() > 2 && log.iter().all(|(sent, _)| sent.address == "/alto/hit")
    }));
    act(&mut app, Action::Filter("kite".into()));
    assert!(
        app.sidebar.monitor.watch.feed.log.is_empty(),
        "filtered at the read"
    );
}

#[test]
fn pause_freezes_the_rows_and_the_scope_line() {
    let (mut app, _receiver) = playing();
    assert!(tick_until(&mut app, |app| !addresses(app).is_empty()));
    let (revision, dirty) = (app.project_revision(), app.is_dirty());
    act(&mut app, Action::Pause);
    let at = app.sidebar.monitor.watch.feed.at;
    assert!(
        !app.sidebar.monitor.watch.feed.log.is_empty(),
        "both views freeze"
    );
    select_track(&mut app, LEAD);
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        send(&mut app, Message::Tick);
    }
    assert_eq!(app.sidebar.monitor.watch.feed.at, at);
    assert_eq!(
        (line(&app).as_str(), addresses(&app)),
        ("Kite 1", vec!["/kite1/hit"])
    );
    act(&mut app, Action::Pause);
    assert_eq!(
        (line(&app).as_str(), addresses(&app)),
        ("Lead", vec!["/lead/hit"])
    );
    assert_eq!((app.project_revision(), app.is_dirty()), (revision, dirty));
}

#[test]
fn clear_counts_from_there_until_the_subject_changes() {
    let (mut app, _receiver) = playing();
    let count = |app: &App| {
        let watch = &app.sidebar.monitor.watch;
        let (rows, _) = face::admitted(&watch.feed, &Default::default(), &watch.baseline);
        rows.first().map_or(0, |(_, count)| *count)
    };
    assert!(tick_until(&mut app, |app| count(app) >= 8));
    let revision = app.project_revision();
    act(&mut app, Action::Clear);
    assert_eq!(count(&app), 0);
    assert!(tick_until(&mut app, |app| (1..6).contains(&count(app))));
    assert_eq!(app.project_revision(), revision, "no edit");
    select_track(&mut app, LEAD);
    select_track(&mut app, KITE);
    assert!(count(&app) >= 8, "counted from the start again");
}

#[test]
fn a_list_left_playing_comes_back_where_it_was_while_its_subject_is_the_same() {
    let (mut app, _receiver) = playing();
    assert!(tick_until(&mut app, |app| !addresses(app).is_empty()));
    let leave = |app: &mut App| {
        act(app, Action::Scrolled(640.0));
        let browser = sidebar::Action::Show(ColumnView::Browser);
        send(app, Message::Sidebar(browser));
    };
    leave(&mut app);
    show(&mut app);
    assert_eq!(app.sidebar.monitor.offset, 640.0);
    leave(&mut app);
    select_track(&mut app, LEAD);
    show(&mut app);
    assert_eq!(app.sidebar.monitor.offset, 0.0, "another subject's list");
}

#[test]
fn a_view_hidden_while_paused_keeps_its_picture_and_starts_over_when_let_go() {
    let (mut app, _receiver) = playing();
    assert!(tick_until(&mut app, |app| !addresses(app).is_empty()));
    act(&mut app, Action::Clear);
    act(&mut app, Action::Pause);
    send(
        &mut app,
        Message::Sidebar(sidebar::Action::Show(ColumnView::Browser)),
    );
    send(&mut app, Message::Tick);
    show(&mut app);
    assert_eq!(addresses(&app), ["/kite1/hit"], "the paused picture");
    act(&mut app, Action::Pause);
    let watch = &app.sidebar.monitor.watch;
    assert!(watch.baseline.is_empty() && watch.cleared.is_none());
}

#[test]
fn another_set_lets_go_of_the_subject_and_keeps_the_view() {
    let mut app = app();
    act(&mut app, Action::View(MonitorView::Log));
    act(&mut app, Action::Filter("hit".into()));
    act(&mut app, Action::Hold);
    act(&mut app, Action::Pause);
    send(&mut app, Message::Files(crate::messages::FileMessage::New));
    let state = &app.sidebar.monitor;
    assert!(state.held.is_none() && !state.paused());
    assert_eq!(
        (state.settings.view, state.settings.filter.as_str()),
        (MonitorView::Log, "hit")
    );
}

fn labels(width: f32, view: MonitorView, output: bool) -> Vec<&'static str> {
    // The column's width less the content's side padding.
    let inner = width - 2.0 * detail::CONTROL_GAP;
    let columns = columns(inner, view, output);
    assert!(
        address_room(inner, &columns) >= 50.0,
        "room for the address at {width}"
    );
    columns
        .into_iter()
        .map(|(column, _)| column.label())
        .collect()
}

#[test]
fn columns_join_as_the_width_grows() {
    let table = |width, output| labels(width, MonitorView::Table, output);
    assert_eq!(table(120.0, true), ["Address", "Arguments"]);
    assert_eq!(table(220.0, false), ["Address", "Arguments"]);
    assert_eq!(table(220.0, true), ["Address", "Output", "Arguments"]);
    assert_eq!(
        table(400.0, true),
        ["Address", "Output", "Arguments", "msg/s", "Count"]
    );
    let every = [
        "Address",
        "Output",
        "Source",
        "Arguments",
        "msg/s",
        "Count",
        "Age",
    ];
    assert_eq!(table(700.0, true), every);
    let log = |width| labels(width, MonitorView::Log, true);
    assert_eq!(log(120.0), ["Address", "Arguments"]);
    assert_eq!(log(400.0), ["Time", "Address", "Output", "Arguments"]);
    assert_eq!(
        log(700.0),
        ["Time", "Address", "Output", "Source", "Arguments"]
    );
}

/// `count` rows and log lines, `/seat/<n>/pos` from Kite 1's clip, put in the view as read.
/// Lines that no engine sent. A view that is paused reads nothing over them.
pub(in crate::sidebar) fn fill(app: &mut App, count: usize) {
    let now = Instant::now();
    let source = Source::clip(KITE, ClipId(1), 0);
    let address = |n: usize| format!("/kite/of/many/seat/{n}/pos");
    let state = &mut app.sidebar.monitor;
    state.watch.feed = Feed {
        at: now,
        rows: (0..count)
            .map(|n| AddressRow {
                output: RX,
                address: address(n),
                last_args: vec![OscType::Float(0.5)],
                count: 7,
                rate: 3.0,
                last_seen: now,
                source,
            })
            .collect(),
        log: (0..count)
            .map(|n| {
                let sent = SentMessage {
                    at: now,
                    output: RX,
                    track: Some(KITE),
                    source,
                    kind: MessageKind::Event,
                    address: address(n),
                    args: vec![OscType::Float(0.5)],
                };
                (sent, UNIX_EPOCH)
            })
            .collect(),
        dropped: 0,
        changed: Default::default(),
    };
}

fn texts(app: &App, width: f32) -> Vec<String> {
    crate::browser::tests::rendered_texts_at(view(app), Size::new(width, 600.0))
}

#[test]
fn only_the_rows_in_sight_are_built_wherever_the_list_is_scrolled() {
    let mut app = app();
    fill(&mut app, 500);
    for view in [MonitorView::Table, MonitorView::Log] {
        app.sidebar.monitor.settings.view = view;
        for (offset, first) in [(0.0, 0), (250.0 * PITCH, 250), (9e6, 500 - 40)] {
            app.sidebar.monitor.offset = offset;
            let rows: Vec<_> = texts(&app, 700.0)
                .into_iter()
                .filter(|text| text.ends_with("/pos"))
                .collect();
            assert!(rows.len() <= 600 / 16 + 1 + OVERSCAN, "{}", rows.len());
            assert!(
                rows.contains(&format!("/kite/of/many/seat/{first}/pos")),
                "{rows:?}"
            );
        }
    }
}

#[test]
fn a_narrow_address_keeps_its_end() {
    let mut app = app();
    fill(&mut app, 12);
    let rows = texts(&app, 150.0);
    assert!(
        rows.iter()
            .any(|t| t.starts_with('\u{2026}') && t.ends_with("seat/11/pos")),
        "{rows:?}"
    );
}

#[test]
fn an_empty_list_says_why() {
    let mut app = app();
    let says = |app: &App, words: &str| texts(app, 220.0).iter().any(|text| text == words);
    assert!(says(&app, "Nothing sent yet"));
    act(&mut app, Action::Filter("xyz".into()));
    assert!(says(&app, "Nothing sent yet"), "the filter hides nothing");
    fill(&mut app, 3);
    assert!(says(&app, "No address contains \"xyz\""));
    assert!(
        !texts(&app, 220.0)
            .iter()
            .any(|text| text.contains("dropped"))
    );
    app.sidebar.monitor.watch.feed.dropped = app.sidebar.monitor.watch.drops_from + 3;
    assert!(says(&app, "3 dropped"));
}

/// What `event`s at `at` in the view, 220 px wide, publish.
fn publishes(app: &App, at: Point, events: &[Event]) -> Vec<Message> {
    let mut element = view(app);
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(220.0, 600.0);
    let limits = layout::Limits::new(Size::ZERO, size);
    let node = element
        .as_widget_mut()
        .layout(&mut tree, &renderer, &limits);
    let mut published = Vec::new();
    for event in events {
        element.as_widget_mut().update(
            &mut tree,
            event,
            Layout::new(&node),
            mouse::Cursor::Available(at),
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut Shell::new(&mut published),
            &Rectangle::with_size(size),
        );
    }
    published
}

#[test]
fn a_row_tells_its_message_inspects_it_and_goes_to_its_source() {
    let mut app = app();
    fill(&mut app, 30);
    let at = Point::new(60.0, 300.0);
    let press = |button| Event::Mouse(mouse::Event::ButtonPressed(button));
    let published = publishes(
        &app,
        at,
        &[Event::Mouse(mouse::Event::CursorMoved { position: at })],
    );
    let about = published.iter().find_map(|message| match message {
        Message::Info(crate::info::Hover::Enter(_, Id::SentRow, Some(subject))) => Some(subject),
        _ => None,
    });
    let Some(crate::info::Subject::Sent(lines)) = about else {
        panic!("{published:?}");
    };
    assert!(
        lines[0].starts_with("/kite/of/many/seat/"),
        "whole: {lines:?}"
    );
    assert!(
        lines[2].starts_with("From ") && lines[2].ends_with(" to bopOS"),
        "{lines:?}"
    );
    assert_eq!(lines[3], "7 messages, 3 msg/s");

    let published = publishes(&app, at, &[press(mouse::Button::Right)]);
    assert!(
        published.iter().any(|m| matches!(
            m,
            Message::Device(crate::device_chain::Action::Monitor(face::Action::Inspect(shot)))
                if shot.address == lines[0]
        )),
        "{published:?}"
    );
    let published = publishes(&app, at, &[press(mouse::Button::Left)]);
    let reveal = published
        .into_iter()
        .find(|m| {
            matches!(
                m,
                Message::Device(crate::device_chain::Action::RevealSource(_))
            )
        })
        .expect("a left click goes to the source");
    select_track(&mut app, LEAD);
    send(&mut app, reveal);
    assert_eq!(app.selection.clip.map(|clip| clip.track), Some(KITE));
}

/// An edit from the keyboard changes the subject before the view is told: the tick reads first.
#[test]
fn a_tick_that_finds_a_new_subject_starts_it_afresh() {
    let (mut app, _receiver) = playing();
    act(&mut app, Action::Clear);
    let watch = &app.sidebar.monitor.watch;
    assert!(watch.cleared.is_some() && !watch.baseline.is_empty());
    act(&mut app, Action::Scrolled(64.0));
    app.focus = Focus::Grid;
    let delete = crate::clip_shortcuts::Shortcut::Delete;
    send(&mut app, Message::ClipShortcut(delete));
    assert_ne!(shown(&app), Followed::Tracks(vec![KITE]), "Kite 1 is gone");
    send(&mut app, Message::Tick);
    let state = &app.sidebar.monitor;
    assert_eq!(state.read_for, Some(shown(&app)));
    assert!(state.watch.cleared.is_none() && state.watch.baseline.is_empty());
    assert_eq!(state.offset, 0.0);
}

#[test]
fn a_paused_log_still_has_what_the_filter_hid() {
    let (mut app, _receiver) = playing();
    let main = app.project().main.id;
    select(
        &mut app,
        crate::grid::Action::SelectColumn(crate::selection::ColumnOwner::Track(main), None),
    );
    act(&mut app, Action::View(MonitorView::Log));
    act(&mut app, Action::Filter("kite".into()));
    let logged = |app: &App| {
        let mut addresses: Vec<_> = (app.sidebar.monitor.log_shown().iter())
            .map(|(sent, _)| sent.address.clone())
            .collect();
        addresses.sort();
        addresses.dedup();
        addresses
    };
    let all = |app: &App| app.engine.sent_table(&SentScope::All, Instant::now());
    assert!(tick_until(&mut app, |app| {
        all(app).len() == 3 && !logged(app).is_empty()
    }));
    act(&mut app, Action::Pause);
    assert_eq!(logged(&app), ["/kite1/hit"]);
    act(&mut app, Action::Filter(String::new()));
    assert_eq!(logged(&app), ["/alto/hit", "/kite1/hit", "/lead/hit"]);
    // However much is kept, the log shows its newest lines only.
    let log = &mut app.sidebar.monitor.watch.feed.log;
    let line = log[0].clone();
    log.resize(LOG_LINES + 100, line);
    assert_eq!(app.sidebar.monitor.log_shown().len(), LOG_LINES);
}

#[test]
fn several_headers_name_the_output_when_a_group_s_member_sends_elsewhere() {
    let mut project = project(9);
    let both = Followed::Tracks(vec![CHOIR, LEAD]);
    assert!(!shows_output(&project, &both), "all to one Output");
    let alto = project.tracks.iter_mut().find(|track| track.id.0 == 3);
    alto.unwrap().route = Route::single(TrackId(1002));
    assert!(shows_output(&project, &both));
}

#[test]
fn a_list_that_empties_comes_back_at_its_top_and_one_that_was_left_where_it_was() {
    let mut app = app();
    fill(&mut app, 100);
    // Paused, so that nothing is read over what `fill` put there.
    app.sidebar.monitor.settings.paused = true;
    let scrolled = |app: &mut App| {
        act(app, Action::Scrolled(640.0));
        assert_eq!(app.sidebar.monitor.offset, 640.0);
    };
    scrolled(&mut app);
    act(&mut app, Action::Filter("no such address".into()));
    assert_eq!(app.sidebar.monitor.offset, 0.0, "the filter hides it all");
    act(&mut app, Action::Filter(String::new()));
    scrolled(&mut app);
    send(
        &mut app,
        Message::Sidebar(sidebar::Action::Show(ColumnView::Browser)),
    );
    show(&mut app);
    assert_eq!(app.sidebar.monitor.offset, 640.0, "another view and back");
    act(&mut app, Action::Clear);
    assert_eq!(app.sidebar.monitor.offset, 0.0, "cleared");
}

/// An LFO sends nothing and nothing passes it, so the column goes on showing its track's messages.
#[test]
fn a_selected_modulator_narrows_nothing() {
    let mut app = app();
    let particles = add_device(&mut app, KITE, NewDevice::Particles);
    let lfo = add_device(&mut app, KITE, NewDevice::Lfo);
    select_device(&mut app, lfo);
    assert_eq!(app.selection.devices, [lfo]);
    assert_eq!(line(&app), "Kite 1");
    assert_eq!(shown(&app), Followed::Tracks(vec![KITE]));
    // Beside another device it adds nothing either.
    app.selection.devices = vec![particles, lfo];
    let alone = Followed::Devices {
        track: KITE,
        devices: vec![particles],
    };
    assert_eq!(shown(&app), alone);
}
