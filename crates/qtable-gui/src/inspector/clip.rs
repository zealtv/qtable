//! Clip properties beside the clip editor: its Events | Envelopes | Overview | Script tabs over the lanes or the text,
//! and one shared footer for the selected hit or point below.
use super::Message;
use super::lane_model::RowKind;
use super::lane_view::EditorTab;
use crate::detail_layout::{self, Layout};
use crate::drafts::DraftKey;
use crate::info::{Help, Id};
use crate::style::detail;
use iced::widget::{Space, column, container, row, scrollable, stack, text};
use iced::{Element, Length};
use qtable_engine::model::{Project, TrackId};
use std::collections::HashMap;

mod footer;

/// The widget id of the Events and Overview lane list, for capture hooks that scroll it.
pub(crate) const LANE_SCROLL: &str = "clip-editor-lane-list";

/// Text by the field it stands in: what is typed and not yet committed, or what the engine said of it.
type Typed = HashMap<DraftKey, String>;

pub fn view<'a>(
    project: &'a Project,
    selected: Option<(TrackId, usize)>,
    (drafts, errors): (&'a Typed, &'a Typed),
    states: (&'a super::clip_panels::State, &'a detail_layout::State),
    controls: crate::drafts::Controls<'a>,
    other_envelopes: bool,
    scripts: crate::script_tab::Shown<'a>,
) -> Layout<'a, Message> {
    let theme = controls.theme();
    let (state, layout_state) = states;
    let Some((track, slot)) = selected else {
        return Layout::empty(&theme, "Select a clip to inspect it.");
    };
    let Some(clip) = super::clip_panel_update::clip(project, track, slot) else {
        return Layout::empty(&theme, "Selected slot is empty.");
    };
    let key = super::event_editor::ClipKey {
        track,
        slot,
        id: clip.id,
        epoch: state.editor.epoch,
    };
    let choice = state.editor.views.choice(project, track, clip.id);
    // One lane: the strip speaks of the chosen argument whether or not the clip has its lane.
    let selection = match choice.one_lane() {
        Some(target) => (
            None,
            None,
            Some(target.clone()),
            state.editor.point_for(key),
        ),
        None => (
            state.editor.lane_for(key, clip),
            state.editor.selected_for(key),
            state.editor.envelope_for(key),
            state.editor.point_for(key),
        ),
    };
    let fields = super::event_strip::Fields {
        track,
        slot,
        drafts,
        errors,
        controls,
        automation: &state.editor.automation,
    };
    let side_panels = || {
        super::clip_panels::sections(
            project,
            clip,
            (track, slot),
            drafts,
            errors,
            (state, layout_state),
            controls,
        )
    };
    let tabs = super::lane_view::tab_bar(&controls, (track, slot), &choice);
    if choice.tab == EditorTab::Script {
        let tools = crate::script_tab::tools(&controls, project, (track, slot), scripts, clip.id);
        let here = crate::info::Here::of(project, track, &state.editor.automation);
        let mut layout = side_panels();
        layout.content = Some(
            column![
                row![tabs, tools].spacing(detail::CONTROL_GAP),
                crate::script_tab::body(&controls, here, scripts, clip.id),
            ]
            .spacing(detail::CONTROL_GAP)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        );
        return layout;
    }
    // Grid keeps Live's far right; Envelopes' choosers and markers live below the lane.
    let tools = row![Space::new().width(Length::Fill)]
        .push(
            text("Grid")
                .size(detail::TEXT_SIZE)
                .color(theme.control_foreground),
        )
        .push(
            detail::dropdown(
                &theme,
                super::event_timeline_math::Grid::ALL,
                Some(state.editor.grid),
                76,
                |grid| Message::Timeline(super::event_editor::Action::Grid(grid)),
            )
            .info(Id::EventGrid, Message::Info),
        )
        .spacing(detail::CONTROL_GAP)
        .align_y(iced::alignment::Vertical::Center)
        .height(detail::HEADER_HEIGHT);
    let (cached_clip, model) = shown_lanes(&state.editor, project, key, clip, choice.tab);
    let live = model.live(project, &state.editor.automation);
    let context_message = state.editor.message_for(key, clip);
    // The Message row's line; Envelopes reads out its chosen argument after the choosers.
    let line = super::message_line::of_tab(project, &state.editor, key, clip, &choice);
    let label_width = super::label_width::current(project, state.editor.label_drag);
    let context = super::event_timeline::Context {
        events_only: choice.tab == EditorTab::Events,
        content: state.editor.shown_content(),
        lane_range: super::event_editor::lanes::range(
            &state.editor,
            key,
            &project.definitions,
            project.track(track),
            clip,
        ),
        revision: state.editor.revision,
        alt_down: state.editor.alt_down,
        shift_down: state.editor.shift_down,
        command_down: state.editor.command_down,
        draw: state.editor.draw.on,
        tempo: project.tempo.bpm(),
        focused: state.editor.focused,
        pad: controls.has(super::event_editor::pad_id(track, slot)),
        held: model.held(project, &state.editor.automation),
        pins: super::event_timeline::pin_texts(project, track, clip),
        message: context_message.clone(),
        // One window for the clip, shared by all three tabs.
        window: state.editor.zooms.window(
            track,
            clip.id,
            super::clip_markers::extent(clip, project.time_signature),
        ),
        label_width,
    };
    // Envelopes' argument as the lane draws it, and its value now (also the choosers' LEDs).
    let chosen = choice.one_lane().map(|target| {
        let mut row = super::lane_view::chosen_row(project, track, &model, target);
        let revision = state.editor.revision;
        let lane = super::event_editor::PointTarget {
            key,
            revision,
            target: target.clone(),
        };
        if let Some(points) = state.editor.picked(&lane) {
            std::rc::Rc::make_mut(&mut row).points = points.to_vec();
        }
        let live = row.live(project, &state.editor.automation);
        (target, row, live)
    });
    let live_chosen = chosen.as_ref().and_then(|(_, _, live)| *live);
    let body: Element<'static, Message> = match (choice.tab, chosen) {
        // All editor: the lane spans the tab, with only its value scale at the left, as Live's.
        (EditorTab::Envelopes, Some((target, chosen, live_chosen))) => {
            let laned = model
                .rows
                .iter()
                .any(|r| matches!(&r.kind, RowKind::Envelope(e) if e.target == *target));
            let unlinked = model.rows.iter().any(
                |r| matches!(&r.kind, RowKind::Envelope(e) if e.target == *target && e.region.is_some()),
            );
            let held = chosen.held(project, &state.editor.automation);
            super::lane_view::view(super::lane_view::Input {
                theme,
                clip: cached_clip,
                model: model.clone(),
                live: &live,
                chosen,
                live_chosen,
                held,
                laned,
                key,
                point: selection.3,
                grid: state.editor.grid,
                signature: project.time_signature,
                playhead: state.editor.playhead_for(target, unlinked),
                context,
                hover: state.editor.hover.clone(),
                others: other_envelopes,
                desk: super::lane_view::picker::Desk {
                    palette: super::lane_view::picker::palette(project, track, target),
                    chip: state.editor.chip,
                    focus: controls.current(),
                    shift: state.editor.shift_down,
                },
            })
        }
        (EditorTab::Envelopes, None) => container(
            text("This device has no argument to automate. Choose another in the Device chooser.")
                .size(detail::TEXT_SIZE)
                .color(theme.label_ink),
        )
        .padding(detail::PANEL_INSET)
        .width(Length::Fill)
        .height(Length::Fill)
        .into(),
        // Script has left above: it has no lanes.
        (EditorTab::Events | EditorTab::Overview | EditorTab::Script, _) => {
            let empty = model.rows.is_empty().then(|| empty_hint(choice.tab));
            let timing = (
                state.editor.grid,
                project.time_signature,
                state.editor.playhead,
                state.editor.lane_playheads.clone(),
            );
            let hover = state.editor.hover.clone();
            let shown_clip = cached_clip.clone();
            let window = context.window;
            let selection = selection.clone();
            let lanes_of = move |model: std::rc::Rc<super::lane_model::LaneModel>| -> Element<'static, Message> {
            let parts = super::event_timeline::view(
                theme,
                (shown_clip.clone(), model, live.clone()),
                key,
                selection.clone(),
                timing.clone(),
                (context.clone(), hover.clone()),
            );
            let lanes = crate::control::viewport::scrolled(theme.pixels, parts.lanes, |shown| { scrollable(shown)
                .id(iced::widget::Id::new(LANE_SCROLL))
                .height(Length::Fill)
                .direction(scrollable::Direction::Vertical(detail::scrollbar())) });
            // The ruler header is the top layer, over the scrolled lanes: it stays where it is
            // while they scroll under it, as in Live's clip editor, and it takes the pointer over
            // its band, so the lanes beneath never see a press meant for the ruler.
            let header = container(parts.header)
                .width(Length::Fill)
                .height(Length::Shrink);
            // Over the canvas, under the ruler and right of the header strip, so the ruler and brace
            // stay usable on an empty clip.
            match empty {
                Some(hint) => stack![
                    lanes,
                    container(text(hint).size(detail::TEXT_SIZE).color(theme.label_ink)).padding(
                        iced::Padding {
                            top: super::event_timeline_math::RULER_HEIGHT
                                + f32::from(detail::PANEL_INSET),
                            // The canvas's width is not known here, so the hint takes the
                            // set's width held only to the least.
                            left: super::label_width::shown(label_width, f32::INFINITY)
                                + f32::from(detail::PANEL_INSET),
                            ..iced::Padding::ZERO
                        }
                    ),
                    header
                ]
                .into(),
                None => stack![lanes, header].into(),
            }
            };
            if model.rows.iter().all(|r| r.kind.group().is_none()) {
                lanes_of(model)
            } else {
                // A group's height follows its stacks, which follow the canvas's width: lay them
                // out for the width the editor is given, as the canvas will draw them.
                let extent = super::clip_markers::extent(&cached_clip, project.time_signature);
                iced::widget::responsive(move |size| {
                    let width = (size.width - detail::SCROLLBAR_GUTTER).max(1.0);
                    let geometry = super::event_timeline_math::Geometry::new(
                        extent,
                        width,
                        window,
                        super::label_width::shown(label_width, width),
                    );
                    lanes_of(std::rc::Rc::new(model.stacked(
                        &cached_clip,
                        |time| geometry.x(time),
                        super::lane_model::group::chip_width,
                    )))
                })
                .into()
            }
        }
    };
    let toolbar = row![tabs, tools.width(Length::Fill)].spacing(detail::CONTROL_GAP);
    let editor = column![
        toolbar,
        body,
        footer::view(
            project,
            key,
            state.editor.revision,
            (
                &choice,
                live_chosen,
                context_message.as_ref(),
                line.as_ref()
            ),
            &fields,
            state
                .editor
                .content
                .as_ref()
                .and_then(|s| s
                    .summary(project.time_signature)
                    .map(|text| (text, &s.hits)))
                .map_or_else(
                    || super::event_strip::view(project, clip, &fields, selection),
                    |(summary, hits)| super::event_strip::several(
                        project, clip, &fields, summary, hits
                    )
                ),
        ),
    ]
    .spacing(detail::CONTROL_GAP)
    .width(Length::Fill)
    .height(Length::Fill);
    let mut layout = side_panels();
    layout.content = Some(editor.into());
    layout
}

/// What an empty Events or Overview says. Events adds how to fill it: its rows come from the track's
/// Surface devices and its message lanes from the Message field below. Overview only says that it is
/// empty.
pub(super) fn empty_hint(tab: EditorTab) -> &'static str {
    match tab {
        EditorTab::Events => {
            "No events yet. Type a message below, or add an event to a Control Surface on this track."
        }
        _ => "No events or envelopes yet.",
    }
}

/// The clip and the lanes the Events or Overview tab shows for it: the cached model (its events
/// only for Events), with each Triggers group the view holds open opened under it. The cache
/// stays closed; a group's chips are stacked later, for the width the editor is given.
pub(super) fn shown_lanes(
    editor: &super::event_editor::State,
    project: &Project,
    key: super::event_editor::ClipKey,
    clip: &qtable_engine::model::Clip,
    tab: EditorTab,
) -> (
    std::rc::Rc<qtable_engine::model::Clip>,
    std::rc::Rc<super::lane_model::LaneModel>,
) {
    let (cached_clip, model) = editor.model_cache.get(project, key, editor.revision, clip);
    let model = if tab == EditorTab::Events {
        editor.model_cache.events()
    } else {
        model
    };
    let open = |device| editor.opened.is_open(key.track, clip.id, device);
    let model = if model
        .rows
        .iter()
        .any(|r| r.kind.group().is_some_and(|g| open(g.device)))
    {
        std::rc::Rc::new(model.opened(&cached_clip, open))
    } else {
        model
    };
    (cached_clip, model)
}

#[cfg(test)]
mod empty_hint_tests {
    use super::*;

    #[test]
    fn an_empty_overview_says_only_that_it_is_empty() {
        assert_eq!(
            empty_hint(EditorTab::Overview),
            "No events or envelopes yet."
        );
    }
}
