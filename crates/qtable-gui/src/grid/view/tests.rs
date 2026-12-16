use super::*;
use crate::grid::HEADER_H;
use crate::{app::App, messages::Message};
use iced::advanced::{Layout as WidgetLayout, Shell, layout, widget::Tree};
use iced::{Event, Size, mouse};
use qtable_engine::{
    engine::Engine,
    model::{Region, Scene, SceneId, Track, TrackId},
};

fn app() -> App {
    App::new(
        Engine::new(Project {
            outputs: (201..=205)
                .map(|id| Track::new_output(TrackId(id), format!("Output {id}"), "localhost", 9000))
                .collect(),
            tracks: (1..=12)
                .map(|id| Track::new(TrackId(id), "Track", 16))
                .collect(),
            scenes: (1..=16)
                .map(|id| Scene {
                    id: SceneId(id),
                    name: format!("Scene {id}"),
                    follow_actions: Default::default(),
                    tempo: None,
                    time_signature: None,
                })
                .collect(),
            ..Project::default()
        })
        .unwrap(),
        "120".into(),
        None,
    )
}

#[test]
fn scroll_updates_keep_region_offsets_independent_and_ignore_main() {
    let mut app = app();
    for (region, offset) in [
        (Region::Tracks, 80),
        (Region::Outputs, 105),
        (Region::Main, 999),
    ] {
        let _ = crate::update::update(
            &mut app,
            Message::Grid(Action::ScrollColumns {
                region,
                footer: true,
                offset,
            }),
        );
    }
    assert_eq!(app.grid_scroll_x, 80);
    assert_eq!(app.output_scroll_x, 105);
    let tracks = scroll_targets(Region::Tracks);
    let outputs = scroll_targets(Region::Outputs);
    assert!(tracks.iter().all(|id| !outputs.contains(id)));
    assert_eq!(tracks.len(), 3, "clips, pinned footer and pinned header");
    assert!(scroll_targets(Region::Main).is_empty());
}

#[test]
fn output_header_slots_and_footer_controls_align_after_mirrored_scroll() {
    let mut app = app();
    let renderer = crate::grid::last_row_tests::renderer();
    let size = Size::new(1280.0, 1000.0);
    // The Detail View's height follows the window size laid out.
    app.dividers.resize_window(size);
    for offset in [0.0, COLUMN_STRIDE, 2.0 * COLUMN_STRIDE] {
        let mut widget = crate::view::view(&app);
        let mut tree = Tree::new(widget.as_widget());
        let node = widget.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, size),
        );
        // Apply precisely the target operation emitted by the update loop for each side.
        for target in scroll_targets(Region::Outputs) {
            let mut operation = iced::advanced::widget::operation::scrollable::scroll_to::<()>(
                iced::widget::Id::new(target),
                scrollable::AbsoluteOffset {
                    x: Some(offset),
                    y: None,
                },
            );
            widget.as_widget_mut().operate(
                &mut tree,
                WidgetLayout::new(&node),
                &renderer,
                &mut operation,
            );
        }
        let rows = crate::grid::last_row_tests::rows_layout(&node).bounds();
        let main = crate::grid::last_row_tests::main_layout(&node).bounds();
        let width = crate::outputs::width(&app);
        let x = main.x - 6.0 - width + GAP + 22.0;
        let mut send = |event: Event, x: f32, y: f32| {
            let mut messages = vec![];
            widget.as_widget_mut().update(
                &mut tree,
                &event,
                WidgetLayout::new(&node),
                mouse::Cursor::Available(iced::Point::new(x, y)),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut Shell::new(&mut messages),
                &iced::Rectangle::with_size(size),
            );
            messages
        };
        let expected = TrackId(201 + (offset / COLUMN_STRIDE) as u64);
        let gutter = send(
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
            main.x - 2.0,
            rows.y + 10.0,
        );
        assert!(
            gutter
                .iter()
                .any(|m| matches!(m, Message::Grid(Action::RegionMenu(Region::Outputs)))),
            "right gutter must contain no output header: {gutter:?}"
        );

        let _ = send(
            Event::Window(iced::window::Event::RedrawRequested(
                std::time::Instant::now(),
            )),
            x,
            rows.y + 10.0,
        );
        let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        let header = send(press.clone(), x, rows.y + 10.0);
        assert!(header.iter().any(|m| matches!(m, Message::Grid(Action::PressHeader(action)) if matches!(action.as_ref(), Action::SelectColumn(crate::selection::ColumnOwner::Track(id), None) if *id == expected))), "header offset={offset}: {header:?}");
        let _ = send(
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            x,
            rows.y + 10.0,
        );
        let slot = send(press.clone(), x, rows.y + HEADER_H + 10.0);
        assert!(slot.iter().any(|m| matches!(m, Message::Grid(Action::SelectColumn(crate::selection::ColumnOwner::Track(id), Some(0))) if *id == expected)), "slot offset={offset}: {slot:?}");
        // The Activator's row is the foot of the Mixer row: its centre sits half a toggle above
        // the row's bottom inset.
        let activator_y = rows.y
            + rows.height
            + FOOTER_H
            + Row::Output.height()
            + Row::Path.height()
            + Row::Mixer.height()
            - crate::style::detail::STRIP_INSET
            - crate::style::detail::CONTROL_HEIGHT / 2.0;
        let mut mixer = send(press, x, activator_y);
        mixer.extend(send(
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            x,
            activator_y,
        ));
        assert!(mixer.iter().any(|m| matches!(m, Message::Outputs(crate::messages::OutputMessage::ToggleOutputEnabled(id)) if *id == expected)), "mixer offset={offset}: {mixer:?}");
    }
}
const COLUMN_STRIDE: f32 = super::super::COLUMN_W + GAP;

/// The cached layers key on what the canvases show, not only on the region's size: the slot rows
/// grow at a steady size when a strip row is unchecked or Map Mode is left, and the track columns
/// widen when the output columns narrow, and the rows or columns that uncovers need their text.
#[test]
fn the_cache_key_follows_the_slot_rows_and_track_columns_at_one_region_size() {
    let size = Size::new(1400.0, 900.0);
    let all = [Row::Output, Row::Path, Row::Mixer, Row::TrackDelay];
    let region = |map_mode, checked: &[Row], between_width| {
        Areas::of(
            size,
            map_mode,
            checked,
            16,
            HEADER_H,
            (between_width, crate::grid::MASTER_W),
        )
    };
    let shown = region(false, &all, 300.0);
    assert_eq!(shown.open_rows, all, "every checked row fits");

    let unchecked = region(false, &all[..3], 300.0);
    assert!(unchecked.body_h > shown.body_h, "the slot rows grow");
    assert_ne!(unchecked.shown, shown.shown, "a strip row unchecked");

    let map_mode = region(true, &all, 300.0);
    assert!(map_mode.body_h < shown.body_h);
    assert_ne!(map_mode.shown, shown.shown, "Map Mode left");

    let narrower = region(false, &all, 100.0);
    assert!(narrower.track_viewport > shown.track_viewport);
    assert_ne!(narrower.shown, shown.shown, "the output columns narrowed");

    assert_eq!(
        region(false, &all, 300.0),
        shown,
        "a steady region keeps it"
    );
}
