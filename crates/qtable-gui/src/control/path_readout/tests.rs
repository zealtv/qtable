use super::*;
use crate::control::LIVE_DARK;
use crate::control::path_field::measure;
use crate::style::detail::TEXT_SIZE;

fn readout(more: usize) -> PathReadout<()> {
    giving_way(more, Short::Cut)
}

fn giving_way(more: usize, short: Short) -> PathReadout<()> {
    PathReadout {
        address: vec![
            Segment::new("Output", "/visuals/stage", Ownership::Inherited),
            Segment::new("Track", "/left", Ownership::Inherited),
            Segment::new("Target", "/bopos", Ownership::Parent),
            Segment::new("Param", "/opacity", Ownership::Own),
        ],
        values: vec![
            ("0.9".to_owned(), Ink::Value).into(),
            ("mode".to_owned(), Ink::Dim).into(),
            ("level".to_owned(), Ink::Automation).into(),
        ],
        more,
        lines: String::new(),
        short,
        boxed: None,
        subject: (),
    }
}

fn text(spans: &[(String, Color)]) -> String {
    spans.iter().map(|(s, _)| s.as_str()).collect()
}

fn width(spans: &[(String, Color)]) -> f32 {
    spans
        .iter()
        .map(|(s, _)| measure(s, Pixels(TEXT_SIZE as f32)))
        .sum()
}

#[test]
fn a_line_that_fits_reads_whole_in_the_path_and_value_inks() {
    let t = LIVE_DARK;
    let line = SpanLine::new(&readout(1), TEXT_SIZE, t, true);
    let spans = line.spans(2000.0);
    assert_eq!(
        text(&spans),
        "/visuals/stage/left/bopos/opacity 0.9 mode level +1"
    );
    let inks: Vec<Color> = spans.iter().map(|(_, c)| *c).collect();
    assert_eq!(
        inks,
        [
            t.text_disabled,
            t.text_disabled,
            t.path_parent,
            t.control_foreground,
            t.control_foreground,
            t.text_disabled,
            t.automation_color,
            t.text_disabled,
        ]
    );
    // Disabled, everything dims but the automation red, which takes its own disabled ink.
    let off = SpanLine::new(&readout(0), TEXT_SIZE, t, false).spans(2000.0);
    assert!(
        off.iter()
            .all(|(_, c)| *c == t.text_disabled || *c == t.automation_disabled)
    );
}

#[test]
fn the_leading_paths_give_way_first_then_the_end_cuts_with_an_ellipsis() {
    let line = SpanLine::new(&readout(0), TEXT_SIZE, LIVE_DARK, true);
    let full = line.spans(2000.0);
    let own_and_values = measure("/opacity 0.9 mode level", Pixels(TEXT_SIZE as f32));
    // A little short: whole leading Paths become `...`, the own piece and values stay.
    let shorter = line.spans(width(&full) - 10.0);
    let shown = text(&shorter);
    assert!(shown.starts_with("..."), "{shown}");
    assert!(shown.ends_with("/opacity 0.9 mode level"), "{shown}");
    assert!(width(&shorter) <= width(&full) - 10.0);
    // Shorter than the own piece and values: the Paths are `...` and the end is cut.
    let budget = own_and_values - 4.0;
    let cut = line.spans(budget);
    let shown = text(&cut);
    assert!(shown.starts_with(".../opacity"), "{shown}");
    assert!(shown.ends_with('…'), "{shown}");
    assert!(width(&cut) <= budget + 0.01, "{shown}");
    // Nothing fits: still no wider than the budget.
    assert!(width(&line.spans(20.0)) <= 20.0 + 0.01);
}

#[test]
fn a_readout_that_gives_way_draws_whole_or_nothing() {
    let line = SpanLine::new(&giving_way(1, Short::GiveWay), TEXT_SIZE, LIVE_DARK, true);
    let full = line.spans(2000.0);
    // Its shortest whole form: `...` for the Paths, then the own piece, values and `+1`.
    let least = measure("...", Pixels(TEXT_SIZE as f32))
        + measure("/opacity 0.9 mode level +1", Pixels(TEXT_SIZE as f32));
    let shortest = line.spans(least + 0.5);
    assert_eq!(text(&shortest), ".../opacity 0.9 mode level +1");
    // Short of the whole line, the Paths still give way first, as when it cuts.
    let shorter = line.spans(width(&full) - 10.0);
    assert!(text(&shorter).starts_with("..."), "{}", text(&shorter));
    assert!(text(&shorter).ends_with("/opacity 0.9 mode level +1"));
    // Below that, nothing at all, where a cutting read-out would end in an ellipsis.
    assert!(line.spans(least - 1.0).is_empty());
    assert!(line.spans(0.0).is_empty());
    let cutting = SpanLine::new(&readout(1), TEXT_SIZE, LIVE_DARK, true).spans(least - 1.0);
    assert!(text(&cutting).ends_with('…'), "{}", text(&cutting));
}

/// Where a read-out gives way it leaves no strip behind: the element the row places is as wide as
/// what it draws, so there is nothing for the pointer to find (and show the Info View's entry for).
#[test]
fn a_readout_that_gave_way_takes_no_room_to_hover() {
    use crate::control_focus::{ControlOwner, View};
    use crate::drafts::{Control, ControlFocus, ControlId, Controls, DraftKey};
    use iced::advanced::{layout, renderer::Headless, widget::Tree};
    use iced::{Renderer, Size};
    let mut future = std::pin::pin!(Renderer::new(
        iced::Font::default(),
        iced::Pixels(TEXT_SIZE as f32),
        Some("tiny-skia")
    ));
    let std::task::Poll::Ready(Some(renderer)) = std::future::Future::poll(
        future.as_mut(),
        &mut std::task::Context::from_waker(std::task::Waker::noop()),
    ) else {
        panic!("software renderer must be available");
    };
    let focus = ControlFocus::default();
    let controls = Controls::new(LIVE_DARK, &focus);
    let width_in = |room: f32| {
        let kind = PathReadout {
            address: readout(0).address,
            values: readout(0).values,
            more: 0,
            lines: String::new(),
            short: Short::GiveWay,
            boxed: None,
            subject: None::<crate::info::Subject>,
        };
        let mut element: iced::Element<'static, crate::messages::Message> = controls.path_readout(
            Control::new(
                ControlId::action(
                    View::Clip,
                    "message line",
                    ControlOwner::ClipSlot(qtable_engine::model::TrackId(1), 0),
                ),
                crate::info::Id::MessageLine,
                kind,
            )
            .role(crate::control::SizeRole::Content),
        );
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(room, 20.0)),
        );
        node.size().width
    };
    assert!(width_in(2000.0) > 100.0, "it draws when there is room");
    assert_eq!(width_in(30.0), 0.0, "it gave way");
    let _: Option<DraftKey> = None;
}

/// Volume's message, with a box per value: the first filled by a variable.
fn boxed(sends: Sends, note: Option<&str>) -> SpanLine {
    let kind = PathReadout {
        address: vec![
            Segment::new("Output", "/visuals", Ownership::Inherited),
            Segment::new("Target", "/bopos", Ownership::Parent),
            Segment::new("Param", "/set/opacity", Ownership::Own),
        ],
        values: vec![
            ReadValue {
                from: Some("track".into()),
                ..("3".to_owned(), Ink::Value).into()
            },
            ("0.85".to_owned(), Ink::Value).into(),
        ],
        more: 0,
        lines: String::new(),
        short: Short::Cut,
        boxed: Some(Boxed {
            name: Some("Opacity".into()),
            sends,
            note: note.map(|n| Note::Next(n.to_owned())),
            keeps_name: false,
        }),
        subject: (),
    };
    SpanLine::new(&kind, TEXT_SIZE, LIVE_DARK, true)
}

/// The texts of a line with boxes, each box in brackets.
fn written(pieces: &[Piece]) -> String {
    let mut line = String::new();
    for piece in pieces {
        let gap = if piece.before > 0.0 { " " } else { "" };
        let (open, close) = (
            if piece.opens { "[" } else { "" },
            if piece.closes { "]" } else { "" },
        );
        line += &format!("{gap}{open}{}{close}", piece.text);
    }
    line
}

fn taken(pieces: &[Piece]) -> f32 {
    pieces
        .iter()
        .map(|p| p.width(Pixels(TEXT_SIZE as f32)))
        .sum()
}

#[test]
fn boxes_stand_after_the_name_and_address_with_what_fills_a_value_before_it() {
    let pieces = boxed(Sends::Never, None).pieces(2000.0);
    assert_eq!(
        written(&pieces),
        "Opacity /visuals/bopos/set/opacity [track 3] [0.85]"
    );
    let t = LIVE_DARK;
    let inks: Vec<Color> = pieces.iter().map(|p| p.colour).collect();
    assert_eq!(
        inks,
        [
            t.control_foreground,
            t.text_disabled,
            t.path_parent,
            t.control_foreground,
            t.path_parent,
            t.control_foreground,
            t.control_foreground,
        ]
    );
}

#[test]
fn short_of_room_the_note_goes_then_the_name_then_the_front_of_the_address() {
    let line = boxed(Sends::Never, Some("note"));
    let whole = line.pieces(2000.0);
    assert!(written(&whole).ends_with("[0.85] note"));
    // Every width from the whole line down: what is left always fits, and goes in that order.
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&whole);
    while budget > 0.0 {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget + 0.01, "{}", written(&pieces));
        let line = written(&pieces);
        if seen.last() != Some(&line) {
            seen.push(line);
        }
        budget -= 0.5;
    }
    assert_eq!(
        seen[..6],
        [
            "Opacity /visuals/bopos/set/opacity [track 3] [0.85] note",
            "Opacity /visuals/bopos/set/opacity [track 3] [0.85]",
            "/visuals/bopos/set/opacity [track 3] [0.85]",
            ".../bopos/set/opacity [track 3] [0.85]",
            ".../set/opacity [track 3] [0.85]",
            ".../opacity [track 3] [0.85]",
        ]
    );
    // The boxes outlast the address, then are cut at their end, closed.
    assert_eq!(seen[6], "... [track 3] [0.85]");
    assert_eq!(seen[7], "[track 3] [0.85]");
    let boxes = |line: &String| line.matches('[').count() == line.matches(']').count();
    assert!(seen.iter().all(boxes), "{seen:?}");
}

/// Dim, between the name and the address, and there as long as any of the message is.
#[test]
fn sends_leads_into_the_message_and_outlasts_the_name_and_the_address() {
    let line = boxed(Sends::Always, Some("note"));
    let whole = line.pieces(2000.0);
    assert_eq!(whole[1].colour, LIVE_DARK.text_disabled);
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&whole) + 0.5;
    while budget > 0.0 {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget + 0.01, "{}", written(&pieces));
        let line = written(&pieces);
        if seen.last() != Some(&line) {
            seen.push(line);
        }
        budget -= 0.5;
    }
    assert_eq!(
        seen[..8],
        [
            "Opacity sends /visuals/bopos/set/opacity [track 3] [0.85] note",
            "Opacity sends /visuals/bopos/set/opacity [track 3] [0.85]",
            "sends /visuals/bopos/set/opacity [track 3] [0.85]",
            "sends .../bopos/set/opacity [track 3] [0.85]",
            "sends .../set/opacity [track 3] [0.85]",
            "sends .../opacity [track 3] [0.85]",
            "sends ... [track 3] [0.85]",
            "sends [track 3] [0.85]",
        ]
    );
    let boxes = seen.iter().filter(|line| line.contains('['));
    assert!(boxes.clone().count() > 8, "the boxes are cut at their end");
    for line in boxes {
        assert!(line.contains("sends "), "{line}");
    }
}

#[test]
fn sends_that_gives_way_goes_after_the_name_and_before_any_of_the_address() {
    let line = boxed(Sends::WithRoom, None);
    let whole = line.pieces(2000.0);
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&whole) + 0.5;
    while seen.len() < 4 {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget + 0.01, "{}", written(&pieces));
        let now = written(&pieces);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        budget -= 0.5;
    }
    assert_eq!(
        seen,
        [
            "Opacity sends /visuals/bopos/set/opacity [track 3] [0.85]",
            "sends /visuals/bopos/set/opacity [track 3] [0.85]",
            "/visuals/bopos/set/opacity [track 3] [0.85]",
            ".../bopos/set/opacity [track 3] [0.85]",
        ]
    );
}

/// A kept name and a `sends` that gives way, on one line: the note, `sends`, the address's front, the name.
#[test]
fn a_kept_name_outlasts_a_sends_that_gives_way() {
    let mut line = boxed(Sends::WithRoom, Some("note"));
    line.boxed.as_mut().unwrap().0.keeps_name = true;
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&line.pieces(2000.0)) + 0.5;
    while budget > 0.0 {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget + 0.01, "{}", written(&pieces));
        let now = written(&pieces);
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        budget -= 0.5;
    }
    assert_eq!(
        seen[..6],
        [
            "Opacity sends /visuals/bopos/set/opacity [track 3] [0.85] note",
            "Opacity sends /visuals/bopos/set/opacity [track 3] [0.85]",
            "Opacity /visuals/bopos/set/opacity [track 3] [0.85]",
            "Opacity .../bopos/set/opacity [track 3] [0.85]",
            "Opacity .../set/opacity [track 3] [0.85]",
            "Opacity .../opacity [track 3] [0.85]",
        ]
    );
}

/// A note at the end stands against the line's right edge, in its shorter form where the whole one
/// doesn't fit, and moves nothing before it.
#[test]
fn a_note_at_the_end_shortens_before_it_goes_and_keeps_to_the_right_edge() {
    let mut line = boxed(Sends::Never, None);
    let (note, ..) = line.boxed.as_mut().unwrap();
    note.note = Some(Note::End {
        whole: "12 points a second".into(),
        short: "12 a second".into(),
        widest: ["12 points a second".into(), "12 a second".into()],
    });
    let whole = line.pieces(2000.0);
    assert_eq!(whole.last().unwrap().colour, LIVE_DARK.path_parent);
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&whole) + 0.5;
    while seen.len() < 4 {
        let now = written(&line.pieces(budget));
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        budget -= 0.5;
    }
    let message = "/visuals/bopos/set/opacity [track 3] [0.85]";
    assert_eq!(
        seen,
        [
            format!("Opacity {message} 12 points a second"),
            format!("Opacity {message} 12 a second"),
            format!("Opacity {message}"),
            message.to_owned(),
        ]
    );
    use iced::advanced::text::Paragraph as _;
    let mut places = |width: f32| {
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, 20.0));
        let renderer = crate::grid::test_renderer();
        let widget: &mut dyn Widget<(), iced::Theme, Renderer> = &mut line;
        let node = widget.layout(&mut Tree::empty(), &renderer, &limits);
        let (note, _, at) = line.shown.last().unwrap();
        let end = at + note.min_bounds().width;
        // The note's own numbers stand in columns, so it is several texts, past the last box.
        let (last, wide) = *line.boxes.last().unwrap();
        let before = line.shown.iter().map(|s| s.2).filter(|x| *x < last + wide);
        let before: Vec<f32> = before.collect();
        (node.size().width, end, before)
    };
    let ((near, near_end, near_before), (far, far_end, far_before)) =
        (places(600.0), places(900.0));
    assert_eq!((near, far), (600.0, 900.0), "it fills its width");
    assert!((near_end - 600.0).abs() < 0.1 && (far_end - 900.0).abs() < 0.1);
    assert_eq!(near_before, far_before);
}

/// The last piece keeps every character that fits before the ellipsis, whatever its length in bytes.
#[test]
fn a_long_value_is_cut_at_the_last_character_that_fits() {
    let value = "héllo wörld – ".repeat(30);
    let mut kind = giving_way(0, Short::Cut);
    kind.address = vec![Segment::new("Param", "/say", Ownership::Own)];
    kind.values = vec![(value.clone(), Ink::Value).into()];
    kind.boxed = Some(Boxed::default());
    let line = SpanLine::new(&kind, TEXT_SIZE, LIVE_DARK, true);
    let size = Pixels(TEXT_SIZE as f32);
    for budget in [60.0, 111.0, 200.0, 333.0, 700.0] {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget, "{budget}");
        let last = &pieces.last().unwrap().text;
        let kept = last.strip_suffix('…').unwrap();
        assert!(value.starts_with(kept), "{budget}");
        let more: String = value.chars().take(kept.chars().count() + 1).collect();
        let longer = measure(&format!("{more}…"), size) - measure(last, size);
        assert!(taken(&pieces) + longer > budget, "{budget}: room for more");
    }
}

/// A row's number outlasts the front of the address, and goes once only the last part is left.
#[test]
fn a_name_that_is_kept_goes_after_the_front_of_the_address() {
    let mut line = boxed(Sends::Always, None);
    let (kept, _, after) = line.boxed.as_mut().unwrap();
    kept.name = Some("5".into());
    kept.keeps_name = true;
    after.push("+1 line".into());
    let mut seen: Vec<String> = Vec::new();
    let mut budget = taken(&line.pieces(2000.0)) + 0.5;
    while budget > 0.0 {
        let pieces = line.pieces(budget);
        assert!(taken(&pieces) <= budget + 0.01, "{}", written(&pieces));
        let line = written(&pieces);
        if seen.last() != Some(&line) {
            seen.push(line);
        }
        budget -= 0.5;
    }
    assert_eq!(
        seen[..7],
        [
            "5 sends /visuals/bopos/set/opacity [track 3] [0.85] +1 line",
            "5 sends .../bopos/set/opacity [track 3] [0.85] +1 line",
            "5 sends .../set/opacity [track 3] [0.85] +1 line",
            "5 sends .../opacity [track 3] [0.85] +1 line",
            "sends .../opacity [track 3] [0.85] +1 line",
            "sends ... [track 3] [0.85] +1 line",
            "sends [track 3] [0.85] +1 line",
        ]
    );
}

// --- what a line keeps between frames ---------------------------------------------------------------

/// A line as a device's foot has it, with a value that moves.
fn foot(value: &str, name: &str) -> PathReadout<()> {
    PathReadout {
        values: vec![
            ReadValue {
                from: Some("x".into()),
                ..(value.to_owned(), Ink::Value).into()
            },
            ("id".to_owned(), Ink::Point).into(),
        ],
        boxed: Some(Boxed {
            name: Some(name.into()),
            sends: Sends::Always,
            note: Some(Note::End {
                whole: "64 points x 25 Hz".into(),
                short: "1600".into(),
                widest: ["64 points x 25 Hz".into(), "1600".into()],
            }),
            keeps_name: false,
        }),
        ..readout(0)
    }
}

/// The line laid out and drawn as a frame does it.
fn drawn(kind: &PathReadout<()>, theme: Theme, enabled: bool, room: f32) -> Vec<u8> {
    use iced::advanced::renderer::Headless as _;
    let mut renderer = crate::grid::test_renderer();
    let mut line = SpanLine::new(kind, TEXT_SIZE, theme, enabled);
    let limits = layout::Limits::new(Size::ZERO, Size::new(room, 20.0));
    let mut tree = Tree::empty();
    type Line<'a> = &'a mut dyn Widget<(), iced::Theme, Renderer>;
    let widget: Line = &mut line;
    let node = widget.layout(&mut tree, &renderer, &limits);
    let viewport = Rectangle::with_size(Size::new(700.0, 20.0));
    widget.draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &renderer::Style::default(),
        Layout::new(&node),
        mouse::Cursor::Unavailable,
        &viewport,
    );
    renderer.screenshot(Size::new(700, 20), 1.0, Color::BLACK)
}

#[test]
fn a_line_that_changes_draws_as_one_never_drawn_before() {
    let dark = LIVE_DARK;
    let light = Theme {
        control_foreground: Color::from_rgb(0.9, 0.2, 0.1),
        text_disabled: Color::from_rgb(0.1, 0.4, 0.9),
        ..dark
    };
    // A value as wide as the last, a wider one, another name, another theme, the device off, less
    // room, and then the first again. With boxes and without.
    let mut frames = vec![
        (foot("0.11", "Pan"), dark, true, 700.0),
        (foot("0.17", "Pan"), dark, true, 700.0),
        (foot("-1000.25", "Pan"), dark, true, 700.0),
        (foot("-1000.25", "Volume"), dark, true, 700.0),
        (foot("-1000.25", "Volume"), light, true, 700.0),
        (foot("-1000.25", "Volume"), light, false, 700.0),
        (foot("-1000.25", "Volume"), light, false, 210.0),
        (foot("0.11", "Pan"), dark, true, 700.0),
        (readout(0), dark, true, 700.0),
        (readout(12), dark, true, 700.0),
        (readout(12), dark, true, 160.0),
    ];
    let mut before = Vec::new();
    for (at, (kind, theme, enabled, room)) in frames.drain(..).enumerate() {
        let now = drawn(&kind, theme, enabled, room);
        assert_ne!(now, before, "frame {at} shows its change");
        // Another thread has kept nothing.
        let fresh = std::thread::spawn(move || drawn(&kind, theme, enabled, room));
        assert_eq!(now, fresh.join().unwrap(), "frame {at}");
        before = now;
    }
}

#[test]
fn a_line_that_stays_the_same_shapes_nothing_and_a_changed_value_only_itself() {
    use crate::control::measure::shaped::count;
    let shapes = |kind: &PathReadout<()>, room: f32| {
        let before = count();
        drawn(kind, LIVE_DARK, true, room);
        count() - before
    };
    for room in [700.0, 160.0] {
        for kind in [foot("0.11", "Pan"), readout(3)] {
            assert!(shapes(&kind, room) > 0, "the first time");
            assert_eq!(shapes(&kind, room), 0, "in {room}");
        }
    }
    shapes(&foot("0.11", "Pan"), 700.0);
    // Its width, and the text itself.
    assert_eq!(shapes(&foot("0.18", "Pan"), 700.0), 2);
}

// --- values that change -------------------------------------------------------------------------------

/// A line with a value of every kind that holds a room, in the order `values` gives them.
fn live(values: [&str; 4], variable: &str) -> SpanLine {
    let rooms = [
        Room::number([-1.0, 1.0], 4),
        Room::number([0.0, 127.0], 0),
        Room::Widest(vec!["off".into(), "wide open".into()]),
        Room::number([0.0, 20_000.0], 4),
    ];
    let value = |(text, room): (&str, Room)| ReadValue {
        room,
        ..(text.to_owned(), Ink::Value).into()
    };
    let mut kind = foot("", "Pan");
    kind.address = vec![
        Segment::new("Output", "/visuals", Ownership::Inherited),
        Segment {
            widest: Some("/voice/000/part".into()),
            ..Segment::new(
                "Target",
                format!("/voice/{variable}/part"),
                Ownership::Parent,
            )
        },
    ];
    kind.values = values.into_iter().zip(rooms).map(value).collect();
    SpanLine::new(&kind, TEXT_SIZE, LIVE_DARK, true)
}

/// Every box and every text outside them keeps its place at every width, whatever the values are, and the same
/// of the line gives way.
#[test]
fn no_box_moves_while_its_values_change() {
    let frames = [
        (["0.50", "7", "off", "20.00"], "1"),
        (["-0.4831", "127", "wide open", "19999.1234"], "111"),
        (["0.1111", "11", "off", "1.11"], "48"),
        (["-1.00", "0", "wide open", "20000.00"], "100"),
    ];
    for width in (0..1_400).map(|half| half as f32 / 2.0) {
        let mut first = None;
        for (values, variable) in frames {
            let mut line = live(values, variable);
            let places = line.places(width);
            let first = first.get_or_insert_with(|| places.clone());
            assert_eq!(places, *first, "{values:?} {variable} at {width}");
        }
    }
}

/// Without boxes too, whether the end is cut or the whole gives way.
#[test]
fn no_value_moves_the_next_in_a_line_without_boxes() {
    let line = |text: &str, short: Short| {
        let mut kind = giving_way(0, short);
        kind.values[0] = ReadValue {
            room: Room::number([0.0, 1.0], 4),
            ..(text.to_owned(), Ink::Value).into()
        };
        SpanLine::new(&kind, TEXT_SIZE, LIVE_DARK, true)
    };
    for short in [Short::Cut, Short::GiveWay] {
        for width in 0..500 {
            // From the last text back, since the value itself is several.
            let places = |text: &str| {
                let mut line = line(text, short);
                line.places(width as f32);
                let texts = line.shown.iter().rev().map(|(_, _, x)| *x);
                (line.shown.len() > 9).then(|| texts.take(2).collect::<Vec<_>>())
            };
            assert_eq!(places("0.4831"), places("0.1111"), "at {width}");
        }
    }
    let after = |text: &str| line(text, Short::Cut).places(2000.0).texts.last().copied();
    assert_eq!(after("0.5"), after("0.48317"));
}

/// The line of the narrowest Surface, with two values: both are there whole, to fewer decimals.
#[test]
fn numbers_give_up_decimals_before_a_box_is_cut() {
    let line = |values: [&str; 2]| {
        let mut kind = foot("", "Pan");
        kind.address = Vec::new();
        let boxed = kind.boxed.as_mut().unwrap();
        (boxed.name, boxed.note, boxed.sends) = (None, None, Sends::Always);
        let value = |text: &str| ReadValue {
            room: Room::number([0.0, 1.0], 4),
            ..(text.to_owned(), Ink::Value).into()
        };
        kind.values = values.map(value).into();
        SpanLine::new(&kind, TEXT_SIZE, LIVE_DARK, true)
    };
    let shown = |values: [&str; 2], width: f32| {
        let mut line = line(values);
        let places = line.places(width);
        let pieces = line.pieces(width).into_iter();
        let texts = pieces.flat_map(|p| p.laid(Pixels(TEXT_SIZE as f32)).texts);
        let all: String = texts.map(|(text, _)| text).collect();
        (all, places)
    };
    let (short, places) = shown(["0.4831", "0.6666"], 120.0);
    assert!(
        short.ends_with("0.480.67") || short.ends_with("0.4830.667"),
        "{short}"
    );
    assert_eq!(shown(["0.50", "1.00"], 120.0).1.boxes, places.boxes);
    let (whole, _) = shown(["0.4831", "0.6666"], 300.0);
    assert!(whole.ends_with("0.48310.6666"), "{whole}");
}
