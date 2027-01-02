use super::*;
use crate::drafts::{ControlFocus, Controls};
use crate::inspector::event_editor::{State, content::Selection, lanes::Identity};
use crate::inspector::event_strip;
use crate::inspector::message_line::{self, Line};
use iced::advanced::{layout, widget::Tree};
use iced::widget::{Space, column, container, text};
use iced::{Point, Size};
use qtable_engine::model::BeatTime;
use std::collections::HashMap;

/// The line with nothing selected: the empty Message field.
fn nothing(
    project: &qtable_engine::model::Project,
    key: ClipKey,
    clip: &qtable_engine::model::Clip,
) -> Option<Line> {
    message_line::of_selection(project, &State::default(), key, clip)
}

#[test]
fn selection_changes_keep_editor_height_in_every_tab() {
    let project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let track = &project.tracks[0];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let target = clip
        .lanes
        .iter()
        .find_map(|l| l.envelope())
        .unwrap()
        .target
        .clone();
    let key = ClipKey {
        track: track.id,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track: track.id,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let renderer = crate::grid::test_renderer();
    // The Script tab has no footer.
    for tab in EditorTab::ALL
        .into_iter()
        .filter(|tab| *tab != EditorTab::Script)
    {
        for width in [320.0, 1000.0] {
            let choice = Choice {
                tab,
                ..Choice::default()
            };
            let mut baseline = None;
            for selection in 0..6 {
                let inspector = match selection {
                    0 => event_strip::view(&project, clip, &fields, (None, None, None, None)),
                    1 => event_strip::view(
                        &project,
                        clip,
                        &fields,
                        (None, None, Some(target.clone()), None),
                    ),
                    2 => event_strip::view(
                        &project,
                        clip,
                        &fields,
                        (None, None, Some(target.clone()), Some(0)),
                    ),
                    3 => event_strip::view(&project, clip, &fields, (Some(0), Some(0), None, None)),
                    _ => {
                        let mut content = Selection::time(key, BeatTime(0)..clip.length(), vec![]);
                        if selection == 4 {
                            content.points = vec![(target.clone(), 0), (target.clone(), 1)];
                        } else {
                            content.hits = vec![0, 1];
                        }
                        detail::panel(
                            crate::control::LIVE_DARK,
                            text(content.summary(project.time_signature).unwrap())
                                .size(detail::TEXT_SIZE),
                        )
                        .into()
                    }
                };
                // Row 1 in each state: the field, a read-out (a lane, a point, a hit, two
                // points), and nothing for several lanes.
                let source = |lane, items| {
                    message_line::of_source(
                        &project,
                        &message_line::Source {
                            track: key.track,
                            slot: key.slot,
                            lane,
                            items,
                        },
                    )
                };
                let envelope = Identity::Envelope(target.clone());
                let line = match selection {
                    0 => nothing(&project, key, clip),
                    1 => source(envelope, vec![]),
                    2 => source(envelope, vec![0]),
                    3 => source(Identity::of_hit(&clip.events[0].definition), vec![0]),
                    4 => source(envelope, vec![0, 1]),
                    _ => None,
                };
                assert_eq!(
                    line.as_ref().map(|l| l.editable),
                    match selection {
                        0 => Some(true),
                        5 => None,
                        _ => Some(false),
                    },
                    "selection {selection}"
                );
                let footer = view(
                    &project,
                    key,
                    0,
                    (&choice, None, None, line.as_ref()),
                    &fields,
                    inspector,
                );
                let mut editor: Element<'_, Message> =
                    column![container(Space::new()).height(Length::Fill), footer]
                        .spacing(detail::CONTROL_GAP)
                        .height(Length::Fill)
                        .into();
                let mut tree = Tree::new(&editor);
                let node = editor.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(width, 300.0)),
                );
                let geometry = (node.children()[0].bounds(), node.children()[1].bounds());
                if let Some(expected) = baseline {
                    assert_eq!(
                        geometry, expected,
                        "{tab:?}, width {width}, selection {selection}"
                    );
                } else {
                    baseline = Some(geometry);
                }
                // Every visible panel fits without scrolling, including the hit arguments.
                if selection == 2 || selection == 3 {
                    let slot = node.children()[1].children().last().unwrap();
                    assert!(slot.children()[1].size().height <= slot.size().height + 0.01);
                }
            }
        }
    }
}

#[test]
fn wrapped_hits_fit_without_scrollbars_and_reserve_their_height_when_unselected() {
    let mut project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/hit-arguments.ron"))
            .unwrap();
    let track = project.tracks[0].id;
    let empty = project
        .hit(
            track,
            BeatTime(960),
            qtable_engine::model::OscAddress::Relative("/empty".into()),
            vec![],
        )
        .unwrap();
    project.tracks[0].slots[0]
        .clip
        .as_mut()
        .unwrap()
        .events
        .push(empty);
    let clip = project.clip(track, 0).unwrap();
    let key = ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let renderer = crate::grid::test_renderer();
    let scroll: Element<'_, Message> = iced::widget::scrollable(Space::new()).into();
    let scroll_tag = Tree::new(&scroll).tag;
    fn has_tag(tree: &Tree, tag: iced::advanced::widget::tree::Tag) -> bool {
        tree.tag == tag || tree.children.iter().any(|t| has_tag(t, tag))
    }
    let mut heights = vec![];
    for width in [320.0, 600.0, 1000.0] {
        let mut baseline = None;
        for tab in [EditorTab::Events, EditorTab::Overview] {
            let choice = Choice {
                tab,
                ..Choice::default()
            };
            for selected in [None, Some(0), Some(1)] {
                let lane = selected.map(|i| {
                    clip.lane_refs()
                        .iter()
                        .position(|r| *r == clip.events[i].definition)
                        .unwrap()
                });
                let panel =
                    event_strip::view(&project, clip, &fields, (lane, selected, None, None));
                let mut panel_tree = Tree::new(&panel);
                assert!(
                    !has_tag(&panel_tree, scroll_tag),
                    "hit inspector must not scroll"
                );
                let mut natural =
                    event_strip::view(&project, clip, &fields, (lane, selected, None, None));
                let natural_size = natural
                    .as_widget_mut()
                    .layout(
                        &mut panel_tree,
                        &renderer,
                        &layout::Limits::new(Size::ZERO, Size::new(width, 2000.0)),
                    )
                    .size();
                // A hit reads its message out; nothing selected is the field.
                let line = match selected {
                    Some(i) => message_line::of_source(
                        &project,
                        &message_line::Source {
                            track,
                            slot: 0,
                            lane: Identity::of_hit(&clip.events[i].definition),
                            items: vec![i],
                        },
                    ),
                    None => nothing(&project, key, clip),
                };
                assert!(line.is_some());
                let mut footer = view(
                    &project,
                    key,
                    0,
                    (&choice, None, None, line.as_ref()),
                    &fields,
                    panel,
                );
                let mut tree = Tree::new(&footer);
                assert!(!has_tag(&tree, scroll_tag), "footer must not scroll");
                let node = footer.as_widget_mut().layout(
                    &mut tree,
                    &renderer,
                    &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
                );
                // The Message field's row, then the inspector slot.
                let slot = node.children().last().unwrap();
                let visible = &slot.children()[1];
                assert_eq!(
                    visible.size(),
                    natural_size,
                    "fields must retain their natural height"
                );
                assert!(visible.size().height <= slot.size().height);
                if let Some(expected) = baseline {
                    assert_eq!(node.size(), expected, "{tab:?}, selection {selected:?}");
                } else {
                    baseline = Some(node.size());
                }
            }
        }
        heights.push(baseline.unwrap().height);
    }
    assert!(
        heights[0] > heights[1],
        "narrow columns reserve extra rows: {heights:?}"
    );
    assert!(heights[1] >= heights[2]);
}

/// The lanes fixture's clip, linked as it is and with its first envelope unlinked, and the
/// Envelopes choice of that envelope.
fn envelopes() -> (
    qtable_engine::model::Project,
    qtable_engine::model::Project,
    ClipKey,
    Choice,
) {
    let linked =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let track = linked.tracks[0].id;
    let clip = linked.clip(track, 0).unwrap();
    let target = clip
        .lanes
        .iter()
        .find_map(|l| l.envelope())
        .unwrap()
        .target
        .clone();
    let key = ClipKey {
        track,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let mut unlinked = linked.clone();
    let region = unlinked.clip(track, 0).unwrap().region();
    for lane in &mut unlinked.tracks[0].slots[0].clip.as_mut().unwrap().lanes {
        if let qtable_engine::model::Lane::Envelope(envelope) = lane
            && envelope.target == target
        {
            envelope.region = Some(region);
        }
    }
    let choice = Choice {
        tab: EditorTab::Envelopes,
        device: Some(target.device),
        argument: Some(target),
        only_adjusted: false,
    };
    (linked, unlinked, key, choice)
}

/// The Envelopes bar's items laid out at `width`, through the footer's real view: the two
/// choosers, Linked, then (unlinked) Loop, Start and End, Position and Length, then the
/// read-out if `line` gives one. A hidden item is None.
fn envelope_bar(
    project: &qtable_engine::model::Project,
    (key, choice): (ClipKey, &Choice),
    line: Option<&Line>,
    width: f32,
) -> Vec<Option<iced::Rectangle>> {
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track: key.track,
        slot: key.slot,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let mut footer = view(
        project,
        key,
        0,
        (choice, None, None, line),
        &fields,
        Space::new().into(),
    );
    let renderer = crate::grid::test_renderer();
    let mut tree = Tree::new(&footer);
    let scroll: Element<'_, Message> = iced::widget::scrollable(Space::new()).into();
    let scroll_tag = Tree::new(&scroll).tag;
    fn has_tag(tree: &Tree, tag: iced::advanced::widget::tree::Tag) -> bool {
        tree.tag == tag || tree.children.iter().any(|child| has_tag(child, tag))
    }
    assert!(
        !has_tag(&tree, scroll_tag),
        "the Envelopes bar never scrolls"
    );
    let node = footer.as_widget_mut().layout(
        &mut tree,
        &renderer,
        &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
    );
    // The footer's first row is the bar in its container, in the inset both bars take.
    let inset = &node.children()[0];
    let held = &inset.children()[0];
    let bar = &held.children()[0];
    let origin = inset.bounds().position()
        + (held.bounds().position() - Point::ORIGIN)
        + (bar.bounds().position() - Point::ORIGIN);
    bar.children()
        .iter()
        .map(|item| {
            let bounds = item.bounds();
            (bounds.size() != Size::ZERO).then(|| bounds + iced::Vector::new(origin.x, origin.y))
        })
        .collect()
}

/// A narrow Detail View drops the Envelopes bar's groups whole, in order, rather than scroll
/// it: Position and Length together, then Start and End, then Loop. The choosers and Linked
/// never leave, and the groups come back in reverse as it widens.
#[test]
fn a_narrow_envelopes_bar_drops_whole_groups_in_order_and_never_scrolls() {
    let (_, unlinked, key, choice) = envelopes();
    let at = |width| envelope_bar(&unlinked, (key, &choice), None, width);
    let full = at(4000.0);
    assert_eq!(
        full.len(),
        6,
        "choosers, Linked, Loop, Start-End, Position-Length"
    );
    assert!(full.iter().all(Option::is_some));
    let right = |items: &[Option<iced::Rectangle>]| {
        items
            .iter()
            .flatten()
            .map(|r| r.x + r.width)
            .fold(0.0_f32, f32::max)
    };
    let gap = detail::CONTROL_GAP;
    let width = |i: usize| full[i].unwrap().width;
    // The bar's right inset is room it needs too.
    let natural = right(&full) + f32::from(detail::PANEL_INSET);
    let shown = |items: &[Option<iced::Rectangle>]| -> Vec<bool> {
        items.iter().map(Option::is_some).collect()
    };
    assert_eq!(shown(&at(natural)), [true; 6]);
    let no_position = natural - width(5) - gap;
    assert_eq!(
        shown(&at(natural - 1.0)),
        [true, true, true, true, true, false],
        "Position and Length leave together, first"
    );
    // (A hundredth over each boundary, for the sums' rounding.)
    assert_eq!(shown(&at(no_position + 0.01)), shown(&at(natural - 1.0)));
    let no_start = no_position - width(4) - gap;
    assert_eq!(
        shown(&at(no_position - 1.0)),
        [true, true, true, true, false, false],
        "then Start and End"
    );
    assert_eq!(
        shown(&at(no_start - 1.0)),
        [true, true, true, false, false, false],
        "then Loop"
    );
    let least = no_start - width(3) - gap;
    assert_eq!(
        shown(&at(least - 1.0)),
        [true, true, true, false, false, false],
        "the choosers and Linked never leave"
    );
    // What stays never squeezes while a group is left to leave.
    for width in [natural, no_position + 0.01, no_start + 0.01, least + 0.01] {
        for (item, whole) in at(width).iter().zip(&full) {
            if let (Some(item), Some(whole)) = (item, whole) {
                assert_eq!(item.width, whole.width, "at {width}");
            }
        }
    }
}

/// Where the choosers and Linked alone don't fit, the choosers give up the width, evenly, and
/// Linked stays whole inside the bar's inset: down to the narrowest window.
#[test]
fn linked_stays_inside_the_narrowest_view_and_the_choosers_give_the_width() {
    let (linked, unlinked, key, choice) = envelopes();
    let inset = f32::from(detail::PANEL_INSET);
    for project in [&linked, &unlinked] {
        let at = |width| envelope_bar(project, (key, &choice), None, width);
        let full = at(4000.0);
        let item = |items: &[Option<iced::Rectangle>], i: usize| items[i].expect("it never leaves");
        let whole = item(&full, 2);
        let mut width = whole.x + whole.width + inset;
        while width >= NARROWEST {
            let now = at(width);
            let [device, control, link] = [0, 1, 2].map(|i| item(&now, i));
            assert_eq!(link.width, whole.width, "Linked is whole at {width}");
            assert!(
                link.x + link.width <= width - inset + 0.01,
                "{link:?} at {width}"
            );
            assert_eq!(device.width, control.width, "at {width}");
            assert!(device.x + device.width < control.x && control.x + control.width < link.x);
            width -= 1.0;
        }
        assert!(item(&at(NARROWEST), 0).width >= 55.0, "enough for a name");
    }
}

/// The bar's width in the narrowest window, beside the left property column, as measured there
/// (`the_envelopes_bar_stays_inside_the_narrowest_window`).
const NARROWEST: f32 = 208.0;

/// The Envelopes bar's read-out: after the groups that show, which stay where they are with or
/// without it, and gone whole (not cut) when the room they leave runs short of it, so it leaves
/// before any group does.
#[test]
fn the_envelopes_readout_follows_the_choosers_and_gives_way_whole() {
    let (linked, unlinked, key, choice) = envelopes();
    let target = choice.argument.clone().unwrap();
    let line = message_line::of_source(
        &linked,
        &message_line::Source {
            track: key.track,
            slot: 0,
            lane: Identity::Envelope(target),
            items: vec![1],
        },
    )
    .unwrap();
    assert!(!line.editable);
    // The read-out's text, whole: `/opacity 0.9` on the lanes fixture (no Paths).
    let text = crate::control::path_field::measure(
        &format!("{} {}", line.address(), line.arguments_text()),
        iced::Pixels(detail::TEXT_SIZE as f32),
    );
    // Its gap and the path field's text inset come before the text.
    let lead = detail::CONTROL_GAP + 5.0;
    let right = |items: &[Option<iced::Rectangle>]| {
        items
            .iter()
            .flatten()
            .map(|r| r.x + r.width)
            .fold(0.0_f32, f32::max)
    };
    // With the bar's right inset, the room it needs.
    let inset = f32::from(detail::PANEL_INSET);
    let natural = |project| right(&envelope_bar(project, (key, &choice), None, 4000.0)) + inset;
    let (narrow, wide) = (natural(&linked), natural(&unlinked));
    assert!(wide > narrow + 100.0, "Unlinked adds the region fields");
    for width in [
        wide + lead + text + 40.0,
        wide + 20.0,
        narrow + lead + text / 2.0,
    ] {
        for (project, natural) in [(&linked, narrow), (&unlinked, wide)] {
            let with = envelope_bar(project, (key, &choice), Some(&line), width);
            let without = envelope_bar(project, (key, &choice), None, width);
            let (readout, groups) = with.split_last().unwrap();
            assert_eq!(
                groups, without,
                "the groups never move for the read-out, at {width}"
            );
            if width - natural >= lead + text {
                let readout = readout.expect("it fits");
                assert!(readout.width >= text - 0.5, "{readout:?} at {width}");
                assert!(
                    (readout.x - right(groups) - detail::CONTROL_GAP).abs() < 0.01,
                    "it follows the last group"
                );
                assert!(readout.x + readout.width <= width - inset + 0.01);
            } else {
                // It draws nothing: what is left of it is at most its text inset.
                assert!(
                    readout.is_none_or(|r| r.width <= lead),
                    "gone whole: {readout:?} at {width}"
                );
            }
        }
    }
}

/// The bounds of the node `path` names (child indices from `node`), in `node`'s frame: a layout
/// node holds its bounds relative to its parent.
fn at_path(node: &layout::Node, path: &[usize]) -> iced::Rectangle {
    let mut offset = iced::Vector::new(0.0, 0.0);
    let mut node = node;
    for &child in path {
        offset += node.bounds().position() - Point::ORIGIN;
        node = &node.children()[child];
    }
    node.bounds() + offset
}

/// The footer's rows start at one x, the panel's inset: the message line's label, the Envelopes
/// choosers, the selected point's Position and the hit row's first item (here Remove hit, the
/// hit holding no arguments). Position takes the time role's width and Value and Curve the
/// Float role's, 4 pt apart, however wide the Detail View (decided 2026-12-17).
#[test]
fn footer_rows_share_the_panel_inset_and_point_fields_keep_their_widths() {
    let project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let track = &project.tracks[0];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let target = clip
        .lanes
        .iter()
        .find_map(|l| l.envelope())
        .unwrap()
        .target
        .clone();
    let key = ClipKey {
        track: track.id,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track: track.id,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let renderer = crate::grid::test_renderer();
    let lay_out = |tab, line: Option<Line>, inspector, width| {
        let choice = Choice {
            tab,
            device: Some(target.device),
            argument: Some(target.clone()),
            only_adjusted: false,
        };
        let mut footer = view(
            &project,
            key,
            0,
            (&choice, None, None, line.as_ref()),
            &fields,
            inspector,
        );
        let mut tree = Tree::new(&footer);
        footer.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
        )
    };
    let inset = f32::from(detail::PANEL_INSET);
    let float = 72.0;
    let time = 100.0;
    for width in [1100.0, 1400.0] {
        // Events, with the hit selected: the message line, then the hit's row in its panel.
        let line = message_line::of_source(
            &project,
            &message_line::Source {
                track: key.track,
                slot: key.slot,
                lane: Identity::of_hit(&clip.events[0].definition),
                items: vec![0],
            },
        );
        let hit = event_strip::view(&project, clip, &fields, (Some(0), Some(0), None, None));
        let events = lay_out(EditorTab::Events, line, hit, width);
        let message = at_path(&events, &[0, 0, 0]);
        // The footer's last row stacks the reserved height under the inspector: its panel, then
        // the hit's row, then the row's first item.
        let remove = at_path(&events, &[1, 1, 0, 0]);
        assert_eq!(message.x, inset, "the message line at {width}");
        assert_eq!(remove.x, inset, "Remove hit at {width}");

        // Envelopes, with the first point selected: the chooser bar, then the point's fields.
        let point = event_strip::view(
            &project,
            clip,
            &fields,
            (None, None, Some(target.clone()), Some(0)),
        );
        let envelopes = lay_out(EditorTab::Envelopes, None, point, width);
        let chooser = at_path(&envelopes, &[0, 0, 0, 0]);
        assert_eq!(chooser.x, inset, "the device chooser at {width}");
        let field = |i| at_path(&envelopes, &[1, 1, 0, i]);
        let (position, value, curve) = (field(0), field(1), field(2));
        assert_eq!(position.x, inset, "Position at {width}");
        assert_eq!(
            [position.width, value.width, curve.width],
            [time, float, float],
            "the fields keep their roles' widths at {width}"
        );
        assert_eq!(value.x, position.x + time + detail::CONTROL_GAP);
        assert_eq!(curve.x, value.x + float + detail::CONTROL_GAP);
    }
}

/// At a Detail View too narrow for all three point fields, Curve leaves whole, last in, first out;
/// Position and Value keep their widths and nothing clips or squeezes (whole elements leave
/// when room runs out, decided 2026-12-20).
#[test]
fn a_narrow_point_row_drops_curve_whole_and_keeps_position_and_value() {
    let project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let track = &project.tracks[0];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let target = clip
        .lanes
        .iter()
        .find_map(|l| l.envelope())
        .unwrap()
        .target
        .clone();
    let key = ClipKey {
        track: track.id,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track: track.id,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let renderer = crate::grid::test_renderer();
    let choice = Choice {
        tab: EditorTab::Envelopes,
        device: Some(target.device),
        argument: Some(target.clone()),
        only_adjusted: false,
    };
    let widths = |width: f32| {
        let point = event_strip::view(
            &project,
            clip,
            &fields,
            (None, None, Some(target.clone()), Some(0)),
        );
        let mut footer = view(
            &project,
            key,
            0,
            (&choice, None, None, None),
            &fields,
            point,
        );
        let mut tree = Tree::new(&footer);
        let node = footer.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
        );
        [0, 1, 2].map(|i| at_path(&node, &[1, 1, 0, i]).width)
    };
    let inset = 2.0 * f32::from(detail::PANEL_INSET);
    let all = 100.0 + 72.0 + 72.0 + 2.0 * detail::CONTROL_GAP + inset;
    assert_eq!(widths(all), [100.0, 72.0, 72.0], "all three fit");
    for width in [
        all - 1.0,
        all - 8.0,
        100.0 + 72.0 + detail::CONTROL_GAP + inset,
    ] {
        assert_eq!(widths(width), [100.0, 72.0, 0.0], "Curve leaves at {width}");
    }
}

/// A point of several numbers: Path leaves first, then Curve, then the numbers together.
#[test]
fn a_narrow_row_of_a_whole_points_fields_drops_them_in_order() {
    use crate::inspector::lane_kind::tests::{circle_and_line, place, placed};
    let project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let project = placed(project, circle_and_line());
    let track = &project.tracks[0];
    let clip = track.slots[0].clip.as_ref().unwrap();
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let fields = Fields {
        track: track.id,
        slot: 0,
        drafts: &drafts,
        errors: &errors,
        controls: Controls::new(crate::control::LIVE_DARK, &focus),
        automation: &[],
    };
    let renderer = crate::grid::test_renderer();
    let shown = |width: f32| {
        let selection = (None, None, Some(place("x")), Some(1));
        let mut row = event_strip::view(&project, clip, &fields, selection);
        let mut tree = Tree::new(&row);
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, 600.0));
        let node = row.as_widget_mut().layout(&mut tree, &renderer, &limits);
        [0, 1, 2, 3, 4].map(|i| at_path(&node, &[0, i]).width > 0.0)
    };
    let inset = 2.0 * f32::from(detail::PANEL_INSET);
    let numbers = 100.0 + 2.0 * (72.0 + detail::CONTROL_GAP) + inset;
    let curve = numbers + 72.0 + detail::CONTROL_GAP;
    assert_eq!(shown(900.0), [true; 5]);
    assert_eq!(shown(curve), [true, true, true, true, false], "Path");
    assert_eq!(
        shown(curve - 1.0),
        [true, true, true, false, false],
        "Curve"
    );
    assert_eq!(shown(numbers), [true, true, true, false, false]);
    assert_eq!(
        shown(numbers - 1.0),
        [true, false, false, false, false],
        "both"
    );
}

/// A colour's point: Fade leaves first, then Curve, then Alpha, then its three other numbers together.
#[test]
fn a_narrow_row_of_a_colours_fields_drops_them_in_order() {
    use crate::inspector::lane_kind::tests::{glow, glowing, red_orange_blue};
    use qtable_engine::model::ColourModel;
    let lanes = || {
        let lanes = std::path::Path::new("tests/fixtures/lanes.ron");
        qtable_engine::file::load(lanes).unwrap()
    };
    let shown = |count: usize, width: f32| {
        let project = glowing(lanes(), (ColourModel::Rgb, count), red_orange_blue());
        let track = &project.tracks[0];
        let clip = track.slots[0].clip.as_ref().unwrap();
        let (drafts, errors) = (HashMap::new(), HashMap::new());
        let focus = ControlFocus::default();
        let fields = Fields {
            track: track.id,
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let selection = (None, None, Some(glow("r")), Some(1));
        let mut row = event_strip::view(&project, clip, &fields, selection);
        let mut tree = Tree::new(&row);
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, 600.0));
        let renderer = crate::grid::test_renderer();
        let node = row.as_widget_mut().layout(&mut tree, &renderer, &limits);
        // Position, the numbers, Curve and Fade.
        (0..count + 3)
            .map(|i| at_path(&node, &[0, i]).width > 0.0)
            .collect::<Vec<_>>()
    };
    let inset = 2.0 * f32::from(detail::PANEL_INSET);
    let one = 72.0 + detail::CONTROL_GAP;
    let numbers = 100.0 + 3.0 * one + inset;
    assert_eq!(shown(3, 900.0), [true; 6]);
    assert_eq!(shown(4, 900.0), [true; 7]);
    let first = |count: usize, of: usize| (0..of).map(|i| i < count).collect::<Vec<_>>();
    assert_eq!(shown(4, numbers + 2.0 * one), first(6, 7), "Fade");
    assert_eq!(shown(4, numbers + one), first(5, 7), "Curve");
    assert_eq!(shown(4, numbers), first(4, 7), "Alpha");
    assert_eq!(shown(4, numbers - 1.0), first(1, 7), "the others");
}

/// An Enum Value takes the width of its longest level, so a long level name shows whole; a
/// Float Value keeps 72 and a short Enum never goes narrower than that (decided 2026-12-19).
#[test]
fn an_enum_value_is_wide_enough_for_its_longest_level_and_a_float_value_stays_72() {
    let mut project =
        qtable_engine::file::load(std::path::Path::new("tests/fixtures/lanes.ron")).unwrap();
    let track = project.tracks[0].clone();
    let clip = track.slots[0].clip.as_ref().unwrap().clone();
    let target = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .map(|e| e.target.clone())
        .find(|t| t.parameter.0 == "mode")
        .unwrap();
    let key = ClipKey {
        track: track.id,
        slot: 0,
        id: clip.id,
        epoch: 0,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let renderer = crate::grid::test_renderer();
    let value_width = |project: &qtable_engine::model::Project,
                       target: &qtable_engine::model::ArgumentRef| {
        let fields = Fields {
            track: track.id,
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
            automation: &[],
        };
        let choice = Choice {
            tab: EditorTab::Envelopes,
            device: Some(target.device),
            argument: Some(target.clone()),
            only_adjusted: false,
        };
        let point = event_strip::view(
            project,
            &clip,
            &fields,
            (None, None, Some(target.clone()), Some(0)),
        );
        let mut footer = view(project, key, 0, (&choice, None, None, None), &fields, point);
        let mut tree = Tree::new(&footer);
        let node = footer.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(1400.0, 600.0)),
        );
        at_path(&node, &[1, 1, 0, 1]).width
    };
    let face = |label: &str| {
        crate::control::path_field::measure(label, iced::Pixels(detail::TEXT_SIZE as f32))
            + 4.0
            + crate::control::arrow::TEXT_CLEARANCE
    };
    let relabel = |project: &mut qtable_engine::model::Project, label: &str| {
        let definition = project
            .definitions
            .get_mut(qtable_engine::model::DefinitionId(1))
            .unwrap();
        let options = definition
            .parameters
            .iter_mut()
            .find(|p| p.key.0 == "mode")
            .map(|p| &mut p.fields[0].options)
            .unwrap();
        options[1].label = label.to_owned();
    };

    // The fixture's levels (Off, Strobe, Chase, Wash) fit the Float role's width.
    assert_eq!(value_width(&project, &target), 72.0);

    let long = "Strobe sweep, long tail";
    relabel(&mut project, long);
    let wide = value_width(&project, &target);
    assert!(wide > 72.0, "a long level widens the Value: {wide}");
    assert!(
        wide >= face(long),
        "the face shows {long:?} whole: {wide} against {}",
        face(long)
    );

    // The column's limit caps it.
    relabel(&mut project, &"w".repeat(80));
    assert_eq!(
        value_width(&project, &target),
        crate::control::NAME_MAX_WIDTH
    );

    // A Float Value (the Level envelope) keeps 72.
    let level = clip
        .lanes
        .iter()
        .filter_map(|l| l.envelope())
        .map(|e| e.target.clone())
        .find(|t| t.parameter.0 == "level")
        .unwrap();
    assert_eq!(value_width(&project, &level), 72.0);
}

/// An Enum Value's face measures its levels as the pick list draws them, and a level wider than
/// the 220 pt cap ends in `…` on the closed face instead of wrapping (the list keeps the name).
#[test]
fn a_level_wider_than_the_cap_ends_in_an_ellipsis_on_the_face() {
    use crate::control::{NAME_MAX_WIDTH, SizeRole, measure};
    let size = iced::Pixels(detail::TEXT_SIZE as f32);
    let long = "Strobe sweep with a long tail and a slow fade ".repeat(3);
    let role = SizeRole::options([long.as_str()]);
    assert_eq!(role.width(), iced::Length::Fixed(NAME_MAX_WIDTH));
    let shown = role.face_label(&long);
    assert!(
        shown.ends_with('…') && shown.len() < long.len(),
        "{shown:?}"
    );
    let room = NAME_MAX_WIDTH - 4.0 - crate::control::arrow::TEXT_CLEARANCE;
    assert!(measure::width(&shown, measure::Face::picker(size)) <= room);
    // A level that fits shows whole.
    let fits = SizeRole::options(["Off", "Strobe"]);
    assert_eq!(fits.face_label("Strobe"), "Strobe");
}

/// An Enum Value measures its levels with the shaping the pick list draws them in: a name with
/// glyphs the value font lacks (here Japanese, 88 pt where Basic shaping measures 74) gets the
/// room it needs rather than wrapping or clipping on the face.
#[test]
fn a_level_with_fallback_glyphs_gets_the_width_the_pick_list_draws_it_in() {
    use crate::control::{SizeRole, measure};
    let size = iced::Pixels(detail::TEXT_SIZE as f32);
    let label = "強い光、速い点滅の長い名前";
    let drawn = measure::width(label, measure::Face::picker(size))
        + 4.0
        + crate::control::arrow::TEXT_CLEARANCE;
    let basic = measure::width(label, measure::Face::value(size))
        + 4.0
        + crate::control::arrow::TEXT_CLEARANCE;
    assert!(
        drawn > basic,
        "Basic under-measures {label}: {basic} against {drawn}"
    );
    assert!(
        matches!(SizeRole::options([label]).width(), iced::Length::Fixed(w) if w >= drawn.ceil()),
        "{:?} against {drawn}",
        SizeRole::options([label]).width()
    );
}
