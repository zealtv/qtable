use super::*;
use crate::control::LIVE_DARK;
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
            ("0.9".into(), Ink::Value),
            ("mode".into(), Ink::Dim),
            ("level".into(), Ink::Automation),
        ],
        more,
        short,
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
            short: Short::GiveWay,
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
