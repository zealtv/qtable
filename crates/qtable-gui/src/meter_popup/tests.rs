use super::*;
use crate::control::meter::{Faults, Ink, MeterState};
use qtable_engine::engine::Engine;
use qtable_engine::model::{Project, Track};
use qtable_engine::sent::OscType;
use std::time::Duration;

const STRIP: TrackId = TrackId(1);

fn start() -> Instant {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn at(millis: u64) -> Instant {
    start() + Duration::from_millis(millis)
}

fn band(
    address: &str,
    kind: MessageKind,
    rate: f32,
    count: u64,
    last: u64,
    args: &[OscType],
) -> Band {
    Band {
        address: address.into(),
        kind,
        count,
        rate,
        last_send: at(last),
        last_value: args.iter().find_map(|arg| match arg {
            OscType::Float(v) => Some(*v),
            OscType::Int(v) => Some(*v as f32),
            _ => None,
        }),
        last_args: LastArgs::of(args),
        source: qtable_engine::source::Source::Output(qtable_engine::model::TrackId(0)),
    }
}

/// Every source reads the same here; `source_name`'s own tests cover the names.
fn named(_: Source) -> String {
    "Dial cutoff".to_owned()
}

fn lines(
    name: &str,
    state: MeterState,
    meter: Option<&StripMeter>,
    target: &Target,
    now: Instant,
) -> Vec<Line> {
    super::lines(name, state, meter, target, true, now, &named)
}

fn meter(bands: Vec<Band>, other: Option<Band>) -> StripMeter {
    StripMeter {
        strip: STRIP,
        events: 12,
        parameters: 340,
        recent: 20,
        recent_events: 4,
        last_send: Some(at(900)),
        dropped: 0,
        last_dropped: None,
        bands,
        other,
        marks: Vec::new(),
    }
}

fn texts(lines: &[Line]) -> Vec<String> {
    lines
        .iter()
        .map(|line| match line {
            Line::Heading(text) | Line::Note(text) => text.clone(),
            Line::Value { label, value } => format!("{label}: {value}"),
            Line::TableHeader => "ADDRESS TAG KIND /S LAST".to_owned(),
            Line::Address(row) => format!(
                "{} {} {} {} {}",
                row.address, row.tag, row.kind, row.rate, row.last
            ),
            Line::Separator => "-".to_owned(),
        })
        .collect()
}

fn value_of(lines: &[Line], wanted: &str) -> Option<String> {
    lines.iter().find_map(|line| match line {
        Line::Value { label, value } if *label == wanted => Some(value.clone()),
        _ => None,
    })
}

#[test]
fn an_address_band_names_its_address_and_shows_only_that_address() {
    let strip = meter(
        vec![
            band(
                "/a/cue",
                MessageKind::Event,
                0.0,
                3,
                100,
                &[OscType::Int(1)],
            ),
            band(
                "/a/level",
                MessageKind::Parameter,
                12.4,
                1234,
                990,
                &[OscType::Float(0.5), OscType::String("hi".into())],
            ),
        ],
        None,
    );
    let lines = lines(
        "Drums",
        MeterState::default(),
        Some(&strip),
        &Target::Address("/a/level".into()),
        at(1000),
    );
    assert_eq!(lines[0], Line::Heading("/a/level".into()));
    assert_eq!(value_of(&lines, "Sends").as_deref(), Some("Parameter"));
    assert_eq!(value_of(&lines, "Rate").as_deref(), Some("12 /s"));
    assert_eq!(value_of(&lines, "Last send").as_deref(), Some("10 ms ago"));
    assert_eq!(value_of(&lines, "Total sent").as_deref(), Some("1234"));
    assert_eq!(value_of(&lines, "Latest").as_deref(), Some("0.50 hi"));
    // Nothing of the other address, nor of the strip as a whole.
    let all = texts(&lines).join("\n");
    assert!(!all.contains("/a/cue"), "{all}");
    assert!(!all.contains("Drums"), "{all}");
    assert!(value_of(&lines, "Events").is_none() && value_of(&lines, "Parameters").is_none());
}

#[test]
fn an_event_band_says_event_and_a_message_without_arguments_says_none() {
    let strip = meter(vec![band("/hit", MessageKind::Event, 2.0, 7, 0, &[])], None);
    let lines = lines(
        "T",
        MeterState::default(),
        Some(&strip),
        &Target::Address("/hit".into()),
        at(2500),
    );
    assert_eq!(value_of(&lines, "Sends").as_deref(), Some("Event"));
    assert_eq!(value_of(&lines, "Latest").as_deref(), Some("none"));
    assert_eq!(value_of(&lines, "Last send").as_deref(), Some("2 s ago"));
}

#[test]
fn arguments_past_the_four_kept_are_counted_and_long_text_is_cut() {
    let long = OscType::String("a rather long piece of text".into());
    let args = [
        OscType::Int(1),
        OscType::Int(2),
        OscType::Int(3),
        long,
        OscType::Int(5),
        OscType::Int(6),
    ];
    let text = arguments_text(&LastArgs::of(&args));
    assert!(text.starts_with("1 2 3 a rather long"), "{text}");
    assert!(text.contains('…') && !text.contains("piece"), "{text}");
    assert!(text.ends_with(" +2"), "{text}");
}

#[test]
fn a_colour_reads_as_the_monitor_writes_it() {
    let colour = OscType::Color(OscColor {
        red: 255,
        green: 136,
        blue: 0,
        alpha: 128,
    });
    let args = [colour, OscType::Nil];
    let text = arguments_text(&LastArgs::of(&args));
    assert_eq!(text, "#FF880080 ?");
}

#[test]
fn a_strips_table_writes_a_colour_sent_in_one_argument_whole() {
    let colour = |alpha| {
        OscType::Color(OscColor {
            red: 201,
            green: 166,
            blue: 37,
            alpha,
        })
    };
    let sent = |address: &str, args: &[OscType]| {
        band(address, MessageKind::Parameter, 30.0, 90, 990, args)
    };
    let table = |bands| {
        let strip = meter(bands, None);
        overview_lines(MeterState::default(), Some(&strip))
    };
    let lines = table(vec![
        sent("/light/back", &[colour(255)]),
        sent("/light/clear", &[colour(128)]),
        sent("/light/fade", &[OscType::Int(3), colour(255)]),
        sent("/light/named", &[OscType::String("a".into()), colour(255)]),
    ]);
    let last: Vec<String> = rows(&lines).iter().map(|r| r.last.clone()).collect();
    assert_eq!(last, ["#C9A625", "#C9A62580", "3", "#C9A625"]);
    // The column holds every digit, and the address keeps its room.
    let face = Face::canvas(TEXT_SIZE as f32);
    let column = last_width(&lines);
    for text in &last {
        assert_eq!(fit(text, column, face), *text);
    }
    let plain = table(vec![sent("/light/back", &[OscType::Float(0.123_456_79)])]);
    assert_eq!(
        last_width(&plain),
        LAST_W,
        "a number leaves the column as it was"
    );
    assert_eq!(width(&lines) - width(&plain), column - LAST_W);
}

#[test]
fn other_says_what_it_folds_in_and_shows_its_own_readings() {
    let other = band(
        "",
        MessageKind::Parameter,
        40.0,
        900,
        950,
        &[OscType::Float(0.25)],
    );
    let strip = meter(Vec::new(), Some(other));
    let lines = lines(
        "Group",
        MeterState::default(),
        Some(&strip),
        &Target::Other,
        at(1000),
    );
    assert_eq!(lines[0], Line::Heading("Other".into()));
    let note = texts(&lines)[1].clone();
    assert!(
        note.contains("past the sixteen") && note.contains("folded"),
        "{note}"
    );
    assert_eq!(value_of(&lines, "Rate").as_deref(), Some("40 /s"));
    assert_eq!(value_of(&lines, "Total sent").as_deref(), Some("900"));
    assert_eq!(value_of(&lines, "Latest").as_deref(), Some("0.25"));
}

#[test]
fn a_band_the_engine_no_longer_lists_says_so_instead_of_inventing_readings() {
    let strip = meter(vec![band("/a", MessageKind::Event, 1.0, 1, 0, &[])], None);
    let gone = lines(
        "T",
        MeterState::default(),
        Some(&strip),
        &Target::Address("/b".into()),
        at(10),
    );
    assert_eq!(gone[0], Line::Heading("/b".into()));
    assert!(matches!(gone.last(), Some(Line::Note(_))), "{gone:?}");
    assert!(value_of(&gone, "Rate").is_none());
    let nothing = lines("T", MeterState::default(), None, &Target::Other, at(10));
    assert!(matches!(nothing.last(), Some(Line::Note(_))), "{nothing:?}");
}

fn overview_lines(state: MeterState, strip: Option<&StripMeter>) -> Vec<Line> {
    lines("Pad", state, strip, &Target::Overview, at(1000))
}

fn rows(lines: &[Line]) -> Vec<&AddressRow> {
    lines
        .iter()
        .filter_map(|line| match line {
            Line::Address(row) => Some(row),
            _ => None,
        })
        .collect()
}

#[test]
fn the_overview_is_the_closer_look_a_name_a_muted_summary_and_a_table_of_addresses() {
    let strip = meter(
        vec![
            band(
                "/stage/pad/cue",
                MessageKind::Event,
                0.0,
                3,
                100,
                &[OscType::String("go".into())],
            ),
            band(
                "/stage/pad/cutoff",
                MessageKind::Parameter,
                7.3,
                400,
                990,
                &[OscType::Float(0.35)],
            ),
            band(
                "/stage/pad/note",
                MessageKind::Event,
                3.6,
                50,
                900,
                &[OscType::Int(60), OscType::Int(100), OscType::Float(0.7)],
            ),
        ],
        None,
    );
    let lines = overview_lines(MeterState::default(), Some(&strip));
    assert_eq!(lines[0], Line::Heading("Pad".into()));
    assert_eq!(
        lines[1],
        Line::Note("sending \u{b7} 4 events/s, 16 parameter sends/s".into()),
        "the state, then events and parameter sends a second"
    );
    assert!(lines.contains(&Line::TableHeader));
    let table = rows(&lines);
    let shown: Vec<_> = table
        .iter()
        .map(|r| {
            (
                r.address.as_str(),
                r.tag.as_str(),
                r.kind,
                r.rate.as_str(),
                r.last.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("/stage/pad/cue", ",s", "event", "0", ""),
            ("/stage/pad/cutoff", ",f", "param", "7.3", "0.35"),
            ("/stage/pad/note", ",iif", "event", "3.6", "60"),
        ],
        "address order, each with its latest tag, kind, rate and first number"
    );
    // Not the old readings, and no source column or footer.
    let all = texts(&lines).join("\n");
    for gone in ["Last send", "Parameters", "Events", "SRC", "closer look"] {
        assert!(!all.contains(gone), "{gone}: {all}");
    }
}

#[test]
fn other_is_the_last_row_of_the_table_and_dim() {
    let strip = meter(
        vec![band("/a", MessageKind::Event, 1.0, 1, 0, &[])],
        Some(band(
            "",
            MessageKind::Parameter,
            21.0,
            3400,
            0,
            &[OscType::Float(0.5)],
        )),
    );
    let lines = overview_lines(MeterState::default(), Some(&strip));
    let table = rows(&lines);
    assert_eq!(table.len(), 2);
    assert!(!table[0].other);
    assert!(table[1].other);
    assert_eq!(table[1].address, "other");
    assert_eq!((table[1].kind, table[1].rate.as_str()), ("param", "21"));
}

#[test]
fn a_strip_with_no_table_yet_says_nothing_has_come_since_the_popup_opened() {
    let strip = meter(Vec::new(), None);
    let lines = overview_lines(MeterState::default(), Some(&strip));
    assert!(rows(&lines).is_empty() && !lines.contains(&Line::TableHeader));
    assert_eq!(
        lines.last(),
        Some(&Line::Note("Nothing sent since this opened.".into()))
    );
    // And a strip that has not sent at all reads the same, quiet.
    let never = overview_lines(MeterState::default(), None);
    assert_eq!(
        never[1],
        Line::Note("quiet \u{b7} 0 events/s, 0 parameter sends/s".into())
    );
}

#[test]
fn an_empty_table_the_meter_kept_all_along_does_not_speak_of_the_popup() {
    use crate::meter_setting::MeterChoice;
    for (choice, says) in [
        (MeterChoice::PeakFlow, "Nothing sent since this opened."),
        (MeterChoice::AddressBands, "Nothing heard yet."),
        (MeterChoice::RasterScope, "Nothing heard yet."),
    ] {
        let mut app = app();
        let _ = app.remote.set_meter(choice);
        crate::settings_pane::apply_meter(&app);
        let open = Open {
            at: Point::ORIGIN,
            strip: STRIP,
            target: Target::Overview,
        };
        let lines = open_lines(&app, &open, Instant::now());
        assert_eq!(lines.last(), Some(&Line::Note(says.into())), "{choice:?}");
    }
}

#[test]
fn the_summary_names_the_state_the_meter_shows_by_colour() {
    let quiet = {
        let mut strip = meter(Vec::new(), None);
        strip.recent = 0;
        strip.recent_events = 0;
        strip
    };
    let state = |ink, deferring, dropped| MeterState {
        ink,
        faults: Faults { deferring, dropped },
    };
    let summary = |state, strip: Option<&StripMeter>| match &overview_lines(state, strip)[1] {
        Line::Note(text) => text.clone(),
        other => panic!("{other:?}"),
    };
    let rates = " \u{b7} 0 events/s, 0 parameter sends/s";
    assert_eq!(
        summary(state(Ink::Sending, false, false), Some(&quiet)),
        format!("quiet{rates}")
    );
    assert_eq!(
        summary(state(Ink::Nowhere, false, false), Some(&quiet)),
        format!("sends nowhere{rates}")
    );
    assert_eq!(
        summary(state(Ink::Sending, true, true), Some(&quiet)),
        format!("quiet \u{b7} over budget \u{b7} dropped sends{rates}")
    );
    // Off shows no rates and, as its fault cell hides, no fault.
    assert_eq!(summary(state(Ink::Off, true, true), Some(&quiet)), "off");
}

#[test]
fn the_overview_is_wide_for_its_table_and_a_band_popup_narrow() {
    let strip = meter(vec![band("/a", MessageKind::Event, 1.0, 1, 0, &[])], None);
    let table = overview_lines(MeterState::default(), Some(&strip));
    assert_eq!(
        width(&table),
        TABLE_WIDTH + source_width(&table) + menu::COLUMN_GAP,
        "the table's width, and what its SOURCE column needs"
    );
    let single = lines(
        "T",
        MeterState::default(),
        Some(&strip),
        &Target::Address("/a".into()),
        at(0),
    );
    assert_eq!(width(&single), WIDTH);
    const { assert!(TABLE_WIDTH > WIDTH) };
}

#[test]
fn a_band_popup_gains_the_tag_of_its_latest_message() {
    let strip = meter(
        vec![band(
            "/n",
            MessageKind::Event,
            1.0,
            1,
            0,
            &[OscType::Int(60), OscType::Int(100), OscType::Float(0.7)],
        )],
        None,
    );
    let lines = lines(
        "T",
        MeterState::default(),
        Some(&strip),
        &Target::Address("/n".into()),
        at(10),
    );
    assert_eq!(value_of(&lines, "Tag").as_deref(), Some(",iif"));
}

#[test]
fn rates_read_to_one_decimal_below_ten_and_whole_above() {
    for (rate, text) in [
        (0.0, "0 /s"),
        (0.04, "0 /s"),
        (0.5, "0.5 /s"),
        (1.0, "1 /s"),
        (9.94, "9.9 /s"),
        (10.0, "10 /s"),
        (123.4, "123 /s"),
        (f32::NAN, "0 /s"),
        (-3.0, "0 /s"),
    ] {
        assert_eq!(rate_text(rate), text, "{rate}");
    }
}

#[test]
fn the_panel_is_as_tall_as_its_rows_and_separators() {
    let lines = vec![
        Line::Heading("x".into()),
        Line::Separator,
        value("A", "1"),
        value("B", "2"),
        Line::Note("n".into()),
    ];
    assert_eq!(
        height(crate::control::pixels::Pixels::UNFITTED, &lines),
        menu::panel_height(
            crate::control::pixels::Pixels::UNFITTED,
            menu::content_height(4, 1)
        )
    );
}

/// An app with one track and one Output, nothing sent yet.
fn app() -> App {
    let mut project = Project::default();
    project.tracks.push(Track::new(STRIP, "Drums", 0));
    project
        .outputs
        .push(Track::new_output(TrackId(3), "Output", "127.0.0.1", 9001));
    App::new(Engine::new(project).unwrap(), "120".into(), None)
}

fn popup(app: &App) -> Option<Open> {
    match &app.overlay {
        Some(crate::overlay::Overlay::MeterPopup(open)) => Some(open.clone()),
        _ => None,
    }
}

fn right_click(app: &mut App, band: Option<usize>) {
    let _ = crate::update::update(
        app,
        Message::Mixer(crate::mixer_band::MixerMessage::MeterPopup(STRIP, band)),
    );
}

/// Show these addresses on `STRIP` as the Settings choice "Address bands" would draw them.
fn with_bands(app: &mut App, addresses: &[(&str, bool)]) {
    use crate::meter_bands::Held;
    use crate::meter_setting::MeterChoice;
    let held = addresses
        .iter()
        .map(|(address, other)| Held {
            address: (*address).to_owned(),
            other: *other,
            kind: MessageKind::Parameter,
            pattern: None,
            age: 1.0,
            sent: None,
        })
        .collect();
    app.meter_bands.hold(STRIP, held);
    let _ = app.remote.set_meter(MeterChoice::AddressBands);
}

#[test]
fn a_right_click_on_a_band_opens_the_popup_on_that_address_where_the_pointer_is() {
    let mut app = app();
    with_bands(&mut app, &[("/a", false), ("/b", false), ("", true)]);
    app.cursor = Point::new(300.0, 200.0);
    right_click(&mut app, Some(1));
    let open = popup(&app).expect("the popup is open");
    assert_eq!(open.strip, STRIP);
    assert_eq!(open.at, Point::new(300.0, 200.0));
    assert_eq!(open.target, Target::Address("/b".into()));
    // The folded band stands for "other".
    right_click(&mut app, Some(2));
    assert_eq!(popup(&app).unwrap().target, Target::Other);
}

#[test]
fn a_right_click_beside_the_bands_or_on_another_kind_of_meter_opens_the_overview() {
    let mut app = app();
    // Peak and flow draws no bands, so even a band index (from a stale draw) is the overview.
    right_click(&mut app, None);
    assert_eq!(popup(&app).unwrap().target, Target::Overview);
    right_click(&mut app, Some(0));
    assert_eq!(popup(&app).unwrap().target, Target::Overview);
    with_bands(&mut app, &[("/a", false)]);
    right_click(&mut app, None);
    assert_eq!(
        popup(&app).unwrap().target,
        Target::Overview,
        "beside the bands"
    );
    right_click(&mut app, Some(5));
    assert_eq!(
        popup(&app).unwrap().target,
        Target::Overview,
        "past the last band"
    );
    // Score is an overview too.
    let _ = app
        .remote
        .set_meter(crate::meter_setting::MeterChoice::RasterScope);
    right_click(&mut app, Some(0));
    assert_eq!(popup(&app).unwrap().target, Target::Overview);
}

#[test]
fn the_popup_holds_the_keyboard_and_closes_on_escape_and_on_a_click_outside() {
    use iced::keyboard::{Key, Modifiers, key::Named};
    let mut app = app();
    assert!(!crate::menu_keys::is_open(&app));
    right_click(&mut app, None);
    assert!(
        crate::menu_keys::is_open(&app),
        "Space must not start the transport"
    );
    // A key that is not Escape is swallowed and the popup stays.
    let task = crate::menu_keys::keyboard(
        &mut app,
        &Key::Character("a".into()),
        Modifiers::NONE,
        false,
        true,
    );
    assert!(task.is_some() && popup(&app).is_some());
    let task = crate::menu_keys::keyboard(
        &mut app,
        &Key::Named(Named::Escape),
        Modifiers::NONE,
        false,
        true,
    );
    assert!(task.is_some() && popup(&app).is_none());
    // The click-away layer sends CloseOverlay.
    right_click(&mut app, None);
    let _ = crate::update::update(&mut app, Message::CloseOverlay);
    assert!(popup(&app).is_none());
}

/// By the window's own events: a right-click on a strip's meter, then the key.
#[test]
fn escape_closes_the_popup_that_a_right_click_opened() {
    use crate::device_chain::typing_tests::Window;
    use iced::keyboard::{Key, key::Named};
    let mut window = Window::new(app());
    let size = window.size();
    // Down the middle of the first strip, until a press lands on its meter.
    let x = 60.0;
    let mut y = size.height;
    while popup(&window.app).is_none() {
        y -= 10.0;
        assert!(y > 0.0, "no meter under {x}");
        window.click_with(iced::Point::new(x, y), iced::mouse::Button::Right);
        if popup(&window.app).is_none() {
            window.app.close_overlay();
        }
    }
    assert_eq!(popup(&window.app).unwrap().strip, STRIP);
    window.key(Key::Named(Named::Escape));
    assert_eq!(popup(&window.app), None);
}

#[test]
fn the_popup_takes_the_one_overlay_slot() {
    let mut app = app();
    app.open_overlay(crate::overlay::Overlay::SectionsMenu);
    right_click(&mut app, None);
    assert!(popup(&app).is_some());
    app.open_overlay(crate::overlay::Overlay::SectionsMenu);
    assert!(popup(&app).is_none());
}

#[test]
fn the_popup_closes_when_its_strip_goes_away() {
    let mut app = app();
    right_click(&mut app, None);
    app.validate_overlay();
    assert!(popup(&app).is_some(), "its strip is still there");
    app.overlay = Some(crate::overlay::Overlay::MeterPopup(Open {
        at: Point::ORIGIN,
        strip: TrackId(999),
        target: Target::Overview,
    }));
    app.validate_overlay();
    assert!(popup(&app).is_none(), "a strip that no longer exists");
}

#[test]
fn the_view_builds_for_every_surface_with_nothing_to_read() {
    let app = app();
    for target in [
        Target::Overview,
        Target::Other,
        Target::Address("/nothing".into()),
    ] {
        let _ = view(
            &app,
            Open {
                at: Point::new(10.0, 10.0),
                strip: STRIP,
                target,
            },
        );
    }
}

#[test]
fn opening_the_popup_names_its_strip_to_the_engine_and_closing_it_takes_it_back() {
    let mut app = app();
    assert_eq!(
        app.meter_focus, None,
        "nothing is kept while no popup is open"
    );
    right_click(&mut app, None);
    assert_eq!(
        app.meter_focus.map(|(strip, _)| strip),
        Some(STRIP),
        "the popup's strip"
    );
    let _ = crate::update::update(&mut app, Message::CloseOverlay);
    assert_eq!(app.meter_focus, None);
    // Another popover in its place also stops it.
    right_click(&mut app, None);
    assert!(app.meter_focus.is_some());
    let _ = crate::update::update(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Outputs),
    );
    app.open_overlay(crate::overlay::Overlay::SectionsMenu);
    sync_focus(&mut app);
    assert_eq!(app.meter_focus, None);
}

#[test]
fn a_new_project_revision_names_the_lanes_again() {
    let mut app = app();
    right_click(&mut app, None);
    let (_, revision) = app.meter_focus.unwrap();
    app.meter_focus = Some((STRIP, revision.wrapping_sub(1)));
    sync_focus(&mut app);
    assert_eq!(app.meter_focus, Some((STRIP, revision)));
}

fn from(mut band: Band, source: Source) -> Band {
    band.source = source;
    band
}

/// Names for the tests below: a clip reads "clip <slot>", a parameter "Dial cutoff".
fn named_by_kind(source: Source) -> String {
    match source {
        Source::Clip { slot, .. } => format!("clip {}", slot + 1),
        Source::Parameter { .. } => "Dial cutoff".to_owned(),
        _ => "other".to_owned(),
    }
}

fn clip_source(slot: usize) -> Source {
    Source::clip(TrackId(2), qtable_engine::model::ClipId(5), slot)
}

fn parameter_source() -> Source {
    qtable_engine::model::ParameterRef::probe_level(TrackId(2)).source()
}

#[test]
fn each_row_of_the_table_names_what_sent_its_latest_message_and_the_folded_row_names_none() {
    let strip = meter(
        vec![
            from(
                band("/a", MessageKind::Parameter, 1.0, 1, 0, &[]),
                parameter_source(),
            ),
            from(
                band("/b", MessageKind::Event, 1.0, 1, 0, &[]),
                clip_source(2),
            ),
        ],
        Some(from(
            band("", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(0),
        )),
    );
    let lines = super::lines(
        "Pad",
        MeterState::default(),
        Some(&strip),
        &Target::Overview,
        true,
        at(1000),
        &named_by_kind,
    );
    let sources: Vec<_> = rows(&lines).iter().map(|r| r.source.clone()).collect();
    assert_eq!(sources, ["Dial cutoff", "clip 3", ""]);
}

#[test]
fn a_single_band_popup_gains_a_source_row_after_its_tag_and_the_folded_band_has_none() {
    let strip = meter(
        vec![from(
            band("/n", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(3),
        )],
        Some(from(
            band("", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(0),
        )),
    );
    let of = |target: &Target| {
        super::lines(
            "T",
            MeterState::default(),
            Some(&strip),
            target,
            true,
            at(10),
            &named_by_kind,
        )
    };
    let band_lines = of(&Target::Address("/n".into()));
    assert_eq!(value_of(&band_lines, "Source").as_deref(), Some("clip 4"));
    let labels: Vec<_> = band_lines
        .iter()
        .filter_map(|l| match l {
            Line::Value { label, .. } => Some(*label),
            _ => None,
        })
        .collect();
    assert_eq!(&labels[..3], ["Sends", "Tag", "Source"]);
    assert!(
        value_of(&of(&Target::Other), "Source").is_none(),
        "the folded band holds several sources, so it names none"
    );
}

#[test]
fn the_source_column_takes_what_its_longest_name_needs_within_bounds_and_the_panel_follows() {
    let named = |name: &str| {
        let strip = meter(vec![band("/a", MessageKind::Event, 1.0, 1, 0, &[])], None);
        let mut lines = lines_with(&strip, |_| name.to_owned());
        lines.retain(|l| matches!(l, Line::Address(_) | Line::TableHeader));
        lines
    };
    let short = named("clip 1");
    let long = named("12 Atmospheric Pad \u{b7} Dial filter cutoff");
    let huge = named(&"w".repeat(200));
    assert_eq!(
        source_width(&short),
        SOURCE_MIN,
        "short names keep the minimum"
    );
    assert!(source_width(&long) > SOURCE_MIN && source_width(&long) < SOURCE_MAX);
    assert_eq!(
        source_width(&huge),
        SOURCE_MAX,
        "a very long name is cut, not made room for"
    );
    assert!(
        width(&long) > width(&short),
        "the panel widens only as the names need"
    );
    assert_eq!(width(&huge), TABLE_WIDTH + SOURCE_MAX + menu::COLUMN_GAP);
}

fn lines_with(strip: &StripMeter, name: impl Fn(Source) -> String) -> Vec<Line> {
    super::lines(
        "Pad",
        MeterState::default(),
        Some(strip),
        &Target::Overview,
        true,
        at(1000),
        &name,
    )
}

#[test]
fn a_source_gone_shows_in_the_popup_as_gone() {
    let (project, _) = (Project::default(), ());
    let namer = crate::source_name::Namer::for_strip(&project, TrackId(0));
    let strip = meter(
        vec![from(
            band("/a", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(0),
        )],
        None,
    );
    let lines = lines_with(&strip, |source| namer.name(source));
    assert_eq!(rows(&lines)[0].source, crate::source_name::GONE);
}

// ---- reveal ----

/// The messages a left click at the middle of a popup row publishes.
fn click_row(row: &AddressRow) -> Vec<Message> {
    use iced::advanced::{Layout, Shell, layout, widget::Tree};
    use iced::{Event, Rectangle, mouse};
    let app = App::new(
        Engine::new(crate::files::new_project()).unwrap(),
        "120".into(),
        None,
    );
    let line = Line::Address(row.clone());
    let mut element = line_view(
        &app.theme,
        &line,
        TABLE_WIDTH + SOURCE_MIN,
        [SOURCE_MIN, LAST_W],
    );
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&element);
    let size = Size::new(TABLE_WIDTH + SOURCE_MIN, 60.0);
    let node = element.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, size),
    );
    let cursor = mouse::Cursor::Available(Point::new(40.0, 5.0));
    let mut published = Vec::new();
    for event in [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ] {
        let mut shell = Shell::new(&mut published);
        element.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&node),
            cursor,
            &renderer,
            &mut iced::advanced::clipboard::Null,
            &mut shell,
            &Rectangle::with_size(size),
        );
    }
    published
}

#[test]
fn a_table_row_reveals_its_source_on_a_left_click() {
    let strip = meter(
        vec![from(
            band("/a", MessageKind::Parameter, 1.0, 1, 0, &[]),
            parameter_source(),
        )],
        None,
    );
    let lines = lines_with(&strip, |_| "Dial cutoff".to_owned());
    let row = rows(&lines)[0].clone();
    assert_eq!(row.reveal, Some(parameter_source()));
    let published = click_row(&row);
    assert!(
        published.iter().any(|m| matches!(
            m,
            Message::Device(crate::device_chain::Action::RevealSource(s)) if *s == parameter_source()
        )),
        "{published:?}"
    );
}

#[test]
fn the_folded_other_row_and_a_row_whose_source_has_gone_take_no_click() {
    let strip = meter(
        vec![from(
            band("/a", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(0),
        )],
        Some(from(
            band("", MessageKind::Event, 1.0, 1, 0, &[]),
            clip_source(0),
        )),
    );
    let mut lines = lines_with(&strip, |_| "clip 1".to_owned());
    assert_eq!(rows(&lines)[0].reveal, Some(clip_source(0)));
    assert_eq!(rows(&lines)[1].reveal, None, "the folded row never reveals");
    // The project has no such clip any more.
    limit_reveal(&mut lines, &|_| false);
    let rows = rows(&lines);
    assert!(rows.iter().all(|row| row.reveal.is_none()));
    for row in rows {
        assert!(click_row(row).is_empty(), "{row:?}");
    }
}
