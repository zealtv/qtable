//! A cell shows its clip's label: the name, or with none, the clip's first message.
use super::*;
use iced::advanced::{Layout as WidgetLayout, layout, widget::Tree};
use iced::{Color, Size};
use qtable_engine::model::{BeatTime, ClipId, Lane, MessageKey, MessageLane, Project};

/// The first track's cells, drawn.
fn pixels(project: &Project) -> Vec<u8> {
    let size = Size::new(120.0, 240.0);
    let mut widget = test_support::grid(project).with_help(size.width, size.height);
    let mut renderer = test_renderer();
    let mut tree = Tree::new(&widget);
    let node =
        widget
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(size, size));
    widget.as_widget().draw(
        &tree,
        &mut renderer,
        &iced::Theme::Dark,
        &iced::advanced::renderer::Style::default(),
        WidgetLayout::new(&node),
        mouse::Cursor::Unavailable,
        &Rectangle::with_size(size),
    );
    use iced::advanced::renderer::Headless;
    renderer.screenshot(Size::new(120, 240), 1.0, Color::BLACK)
}

fn with_clip(name: &str, message: Option<&str>) -> Project {
    let mut project = crate::files::new_project();
    let mut clip = Clip::new(
        ClipId(1),
        name,
        BeatTime(3840),
        qtable_engine::model::LIVE_CLIP_PALETTE[0],
    )
    .unwrap();
    if let Some(text) = message {
        clip.lanes.push(Lane::Message(
            MessageLane::parse(MessageKey("m1".into()), text).unwrap(),
        ));
    }
    project.tracks[0].slots[0].clip = Some(clip);
    project
}

#[test]
fn a_clip_with_no_name_shows_its_message_and_a_named_clip_its_name() {
    let typed = pixels(&with_clip("", Some("/go 1")));
    assert_eq!(
        typed,
        pixels(&with_clip("/go 1", None)),
        "an unnamed clip reads exactly as if its message were its name"
    );
    assert_ne!(typed, pixels(&with_clip("", None)), "and not blank");
    assert_eq!(
        pixels(&with_clip("Intro", Some("/go 1"))),
        pixels(&with_clip("Intro", None)),
        "a name wins over the message"
    );
}
