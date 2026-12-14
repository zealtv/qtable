use super::*;
use crate::drafts::{ControlFocus, Controls};
use crate::inspector::event_editor::{State, content::Selection, lanes::Identity};
use crate::inspector::event_strip;
use crate::inspector::message_line::{self, Line};
use iced::Size;
use iced::advanced::{layout, widget::Tree};
use iced::widget::{Space, column, container, text};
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
    };
    let renderer = crate::grid::test_renderer();
    for tab in EditorTab::ALL {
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

/// The Envelopes chooser row's read-out: after the choosers and region fields, which stay
/// where they are with or without it, and gone whole (not cut) when the room they leave runs
/// short of it, as it does first when Unlinked shows the region fields.
#[test]
fn the_envelopes_readout_follows_the_choosers_and_gives_way_whole() {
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
        argument: Some(target.clone()),
        only_adjusted: false,
    };
    let (drafts, errors) = (HashMap::new(), HashMap::new());
    let focus = ControlFocus::default();
    let renderer = crate::grid::test_renderer();
    // The chooser row's two parts, laid out at `width`: the choosers and region fields (in their
    // scroller), and the read-out after them, if the row has one.
    let row = |project: &qtable_engine::model::Project, line: Option<&Line>, width: f32| {
        let fields = Fields {
            track,
            slot: 0,
            drafts: &drafts,
            errors: &errors,
            controls: Controls::new(crate::control::LIVE_DARK, &focus),
        };
        let mut footer = view(
            project,
            key,
            0,
            (&choice, None, None, line),
            &fields,
            Space::new().into(),
        );
        let mut tree = Tree::new(&footer);
        let node = footer.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 600.0)),
        );
        let row = &node.children()[0];
        (
            row.children()[0].bounds(),
            row.children().get(1).map(|n| n.bounds()),
        )
    };
    let line = message_line::of_source(
        &linked,
        &message_line::Source {
            track,
            slot: 0,
            lane: Identity::Envelope(target.clone()),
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
    let natural = |project| row(project, None, 4000.0).0.width;
    let (narrow, wide) = (natural(&linked), natural(&unlinked));
    assert!(wide > narrow + 100.0, "Unlinked adds the region fields");
    // Wide enough for both; room for Linked only; room for neither; too narrow for the choosers.
    for width in [
        wide + lead + text + 40.0,
        wide + 20.0,
        narrow + lead + text / 2.0,
        narrow / 2.0,
    ] {
        for (project, natural) in [(&linked, narrow), (&unlinked, wide)] {
            let (choosers, readout) = row(project, Some(&line), width);
            assert_eq!(
                choosers,
                row(project, None, width).0,
                "the choosers never move for the read-out, at {width}"
            );
            assert_eq!(
                choosers.width,
                natural.min(width),
                "nor do they clip for it"
            );
            let readout = readout.expect("the row places the read-out");
            let fits = width - natural >= lead + text;
            if fits {
                assert!(readout.width >= lead + text - 0.5, "{readout:?} at {width}");
                assert!((readout.x - choosers.x - choosers.width).abs() < 0.01);
            } else {
                assert!(
                    readout.width <= lead + 0.01,
                    "gone whole: {readout:?} at {width}"
                );
            }
            assert!(readout.x + readout.width <= width + 0.01);
            assert_eq!(readout.y, choosers.y);
            assert_eq!(readout.height, detail::CONTROL_HEIGHT);
        }
    }
}
