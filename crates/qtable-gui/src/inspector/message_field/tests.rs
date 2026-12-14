//! The Message field through a real focused `text_input`: clicks and key events go to the
//! widget, and what it publishes goes through the app's own update.
use super::*;
use crate::clip_shortcuts::Shortcut;
use crate::inspector::event_editor::{self, lanes};
use iced::advanced::{Layout, Shell, layout, widget::Tree};
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::{Event, Point, Rectangle, Size, mouse};
use qtable_engine::model::{HitRef, Lane};

fn app() -> (App, ClipKey) {
    let project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
    )
    .unwrap();
    let engine = qtable_engine::engine::Engine::new(project).unwrap();
    let mut app = App::new(engine, "120".into(), None);
    app.chrome.detail_open = true;
    app.selection.inspector_tab = crate::inspector_panel::Tab::Clip;
    app.selection.clip = Some(crate::grid::Selection {
        track: TrackId(1),
        slot: 0,
    });
    app.focus = crate::focus::Focus::Detail;
    event_editor::reconcile(&mut app);
    let key = ClipKey {
        track: TrackId(1),
        slot: 0,
        id: app.project().clip(TrackId(1), 0).unwrap().id,
        epoch: app.clip_view.editor.epoch,
    };
    (app, key)
}

fn key(key: Key, text: Option<&str>) -> Event {
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: Modifiers::NONE,
        text: text.map(Into::into),
        repeat: false,
    })
}

/// The bar as the clip editor builds it, kept across events like a window's widget tree.
#[derive(Default)]
struct Field {
    tree: Option<Tree>,
}
const SIZE: Size = Size::new(600.0, 20.0);
impl Field {
    fn event(&mut self, app: &mut App, event: Event, point: Point) {
        let renderer = crate::grid::test_renderer();
        let (messages, captured) = {
            let (track, slot) = (TrackId(1), 0);
            let open = open_key(app, track, slot).unwrap();
            let selected = selected(app, track, slot);
            let fields = Fields {
                track,
                slot,
                drafts: &app.drafts.values,
                errors: &app.drafts.errors,
                controls: app.controls(),
            };
            let line = crate::inspector::message_line::of_selection(
                app.project(),
                &app.clip_view.editor,
                open,
                app.project().clip(track, slot).unwrap(),
            );
            let mut element = bar(
                app.project(),
                open,
                &fields,
                line.as_ref(),
                selected.as_ref(),
            );
            let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
            tree.diff(&element);
            let node = element.as_widget_mut().layout(
                tree,
                &renderer,
                &layout::Limits::new(Size::ZERO, SIZE),
            );
            let mut messages = Vec::new();
            let mut shell = Shell::new(&mut messages);
            element.as_widget_mut().update(
                tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(point),
                &renderer,
                &mut iced::advanced::clipboard::Null,
                &mut shell,
                &Rectangle::with_size(SIZE),
            );
            let captured = shell.is_event_captured();
            (messages, captured)
        };
        for message in messages {
            let _ = crate::update::update(app, crate::messages::Message::Inspector(message));
        }
        if matches!(event, Event::Keyboard(_)) {
            let status = if captured {
                iced::event::Status::Captured
            } else {
                iced::event::Status::Ignored
            };
            if let Some(message) = crate::window_event(event, status) {
                let _ = crate::update::update(app, message);
            }
        }
    }
    /// Click into the field, past its label and any dim Path.
    fn click(&mut self, app: &mut App) {
        let at = Point::new(400.0, 10.0);
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            self.event(app, Event::Mouse(event), at);
        }
    }
    fn type_text(&mut self, app: &mut App, text: &str) {
        for c in text.chars() {
            let c = c.to_string();
            self.event(
                app,
                key(Key::Character(c.as_str().into()), Some(&c)),
                Point::ORIGIN,
            );
        }
    }
    fn named(&mut self, app: &mut App, named: Named, times: usize) {
        for _ in 0..times {
            self.event(app, key(Key::Named(named), None), Point::ORIGIN);
        }
    }
}

fn messages(app: &App) -> Vec<(String, usize)> {
    let clip = app.project().clip(TrackId(1), 0).unwrap();
    clip.lanes
        .iter()
        .filter_map(Lane::message)
        .map(|m| {
            let hits = clip
                .events
                .iter()
                .filter(|e| e.definition == HitRef::Message(m.key.clone()))
                .count();
            (m.text(), hits)
        })
        .collect()
}
fn shown(app: &App) -> String {
    let fields = Fields {
        track: TrackId(1),
        slot: 0,
        drafts: &app.drafts.values,
        errors: &app.drafts.errors,
        controls: app.controls(),
    };
    value(
        app.project(),
        &fields,
        selected(app, TrackId(1), 0).as_ref(),
    )
}

#[test]
fn the_real_message_field_types_retypes_and_a_header_clears_a_lane() {
    let (mut app, key) = app();
    let mut field = Field::default();
    let before = messages(&app);
    assert_eq!(shown(&app), "", "nothing selected: the field is empty");

    // Type a new message: Return adds a lane, selected, and the field shows it.
    field.click(&mut app);
    field.type_text(&mut app, "/cue/go 1");
    field.named(&mut app, Named::Enter, 1);
    let after = messages(&app);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.last().unwrap(), &("/cue/go 1".to_owned(), 0));
    assert!(app.drafts.values.is_empty() && app.drafts.errors.is_empty());
    assert_eq!(shown(&app), "/cue/go 1");
    let new = app
        .project()
        .clip(TrackId(1), 0)
        .unwrap()
        .lanes
        .iter()
        .filter_map(Lane::message)
        .next_back()
        .unwrap()
        .key
        .clone();
    assert_eq!(selected(&app, TrackId(1), 0), Some(new.clone()));

    // Retype the lane with hits: select its header, edit the end of its text, Return.
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    assert_eq!(shown(&app), "/trig/gain lfo sine 0.2 1.0 4s");
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, 2);
    field.type_text(&mut app, "8s");
    field.named(&mut app, Named::Enter, 1);
    let retyped = messages(&app);
    assert_eq!(
        retyped[1],
        ("/trig/gain lfo sine 0.2 1.0 8s".to_owned(), 2),
        "its hits follow"
    );
    assert_eq!(retyped.len(), after.len(), "retyping adds no lane");
    assert_eq!(shown(&app), "/trig/gain lfo sine 0.2 1.0 8s");

    // Escape belongs to the focused field, including a draft on a selected lane.
    let selected_lane = selected(&app, TrackId(1), 0);
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.type_text(&mut app, " draft");
    field.named(&mut app, Named::Escape, 1);
    assert_eq!(selected(&app, TrackId(1), 0), selected_lane);
    assert_eq!(shown(&app), "/trig/gain lfo sine 0.2 1.0 8s");
    assert_eq!(messages(&app), retyped);
    field.click(&mut app);
    field.named(&mut app, Named::Escape, 1);
    assert_eq!(selected(&app, TrackId(1), 0), selected_lane);

    // Clear: Delete on the selected header takes the lane and its hits, in one step.
    app.pending_field = None;
    app.clip_view.editor.focused = true;
    lanes::select(&mut app, key, 3, false);
    let _ = crate::update::update(
        &mut app,
        crate::messages::Message::ClipShortcut(Shortcut::Delete),
    );
    let cleared = messages(&app);
    assert_eq!(cleared.len(), retyped.len() - 1);
    assert!(cleared.iter().all(|(text, _)| !text.ends_with("8s")));
    let hits = app.project().clip(TrackId(1), 0).unwrap().events.len();
    assert_eq!(hits, 3 + 1, "the Target's three hits and m1's one remain");
    assert_eq!(shown(&app), "", "with the lane gone the field is empty");
}

#[test]
fn a_refused_message_keeps_its_draft_and_says_why_in_the_status_bar() {
    let (mut app, _) = app();
    let mut field = Field::default();
    let before = messages(&app);
    field.click(&mut app);
    // The same message as a lane already holds: one message, one lane.
    field.type_text(&mut app, "abs /bop/master 0.8");
    field.named(&mut app, Named::Enter, 1);
    let draft = super::key(TrackId(1), 0);
    assert_eq!(messages(&app), before, "nothing changed");
    assert_eq!(
        app.drafts.values.get(&draft).map(String::as_str),
        Some("abs /bop/master 0.8")
    );
    let error = app
        .drafts
        .errors
        .get(&draft)
        .expect("the field is outlined");
    assert_eq!(app.status.message(), Some(error.as_str()));
    // Worded as the empty slot's field words it, by the field's name.
    assert_eq!(error, "Message: another lane already holds that message");
    // Fixed in place, the draft goes through.
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, 1);
    field.type_text(&mut app, "9");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(messages(&app).last().unwrap().0, "abs /bop/master 0.9");
    assert!(!app.drafts.values.contains_key(&draft));
    // A malformed message is refused the same way: draft kept, reason in the status bar.
    let open = open_key(&app, TrackId(1), 0).unwrap();
    lanes::select(&mut app, open, 2, false);
    event_editor::reconcile(&mut app);
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.type_text(&mut app, " \"open");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(messages(&app)[0].0, "/trig/gain 0 1 2000");
    assert_eq!(
        app.drafts.values.get(&draft).map(String::as_str),
        Some("/trig/gain 0 1 2000 \"open")
    );
    assert!(
        app.status.message().is_some_and(|m| m.contains("quote")),
        "{:?}",
        app.status.message()
    );
}

#[test]
fn the_message_field_stops_at_its_width_in_a_wide_editor() {
    let (app, key) = app();
    let fields = Fields {
        track: TrackId(1),
        slot: 0,
        drafts: &app.drafts.values,
        errors: &app.drafts.errors,
        controls: app.controls(),
    };
    let renderer = crate::grid::test_renderer();
    for width in [300.0, 1600.0] {
        let line = crate::inspector::message_line::of_selection(
            app.project(),
            &app.clip_view.editor,
            key,
            app.project().clip(TrackId(1), 0).unwrap(),
        );
        assert!(line.as_ref().is_some_and(|l| l.editable));
        let mut element = bar(app.project(), key, &fields, line.as_ref(), None);
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(width, 40.0)),
        );
        let field = node.children()[1].children()[0].bounds();
        assert!(
            field.width <= crate::style::detail::MESSAGE_FIELD_WIDTH,
            "{width}: {field:?}"
        );
        assert!(field.x + field.width <= width + 0.5, "{width}: {field:?}");
    }
}

/// Decided 2026-12-14: with a Target lane selected the row reads that lane's message out and
/// takes no typing, so Return adds no message lane; Escape clears the selection, and the field
/// is back to add one.
#[test]
fn return_adds_no_lane_while_a_target_lane_is_selected_and_adds_one_after_escape() {
    let (mut app, key) = app();
    let mut field = Field::default();
    let before = messages(&app);
    // The Target's play lane, by its header (row 0; the message lanes follow its two events).
    lanes::select(&mut app, key, 0, false);
    event_editor::reconcile(&mut app);
    let target = app
        .clip_view
        .editor
        .lanes
        .clone()
        .expect("a header selection");
    assert!(matches!(
        target.items.as_slice(),
        [lanes::Identity::Event(_)]
    ));

    // The row reads out the lane's message; pointing at it names that lane in the Info View.
    field.event(
        &mut app,
        Event::Mouse(mouse::Event::CursorMoved {
            position: Point::new(400.0, 10.0),
        }),
        Point::new(400.0, 10.0),
    );
    assert_eq!(app.info.id(), crate::info::Id::MessageLine);
    assert!(
        matches!(
            app.info.subject(),
            Some(crate::info::Subject::Line(source)) if source.lane == target.items[0]
        ),
        "{:?}",
        app.info.subject()
    );

    // Click where the field was, type a message and press Return: nothing takes it.
    field.click(&mut app);
    field.type_text(&mut app, "/cue 1");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(messages(&app), before, "no lane added");
    assert!(
        !app.drafts.values.contains_key(&super::key(TrackId(1), 0)),
        "nothing was typed into the row"
    );
    // Even a draft submitted for the row, as a click outside a field would, adds nothing.
    submit(&mut app, (TrackId(1), 0), "/cue 1");
    assert_eq!(messages(&app), before, "no lane added by a submit");
    assert_eq!(app.clip_view.editor.lanes, Some(target), "still selected");

    // Escape clears the selection; the field is back and Return adds a lane.
    // The keys went to the window, which takes keyboard ownership from the editor; a press in
    // the editor gives it back, so Escape reaches its selection.
    event_editor::handle(&mut app, event_editor::Action::Focus(key));
    field.named(&mut app, Named::Escape, 1);
    assert!(app.clip_view.editor.lanes.is_none(), "Escape cleared it");
    field.click(&mut app);
    field.type_text(&mut app, "/cue 1");
    field.named(&mut app, Named::Enter, 1);
    let after = messages(&app);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.last().unwrap(), &("/cue 1".to_owned(), 0));
}

/// Row 1 in each state of the design of 2026-12-14: the field (one text input) with nothing or
/// a message lane selected; a read-out (none) for a Target lane or hit; nothing (none) for
/// several lanes; the same height every time.
#[test]
fn the_row_is_the_field_a_readout_or_nothing_at_one_height() {
    use iced::advanced::widget::operation::{Operation, Outcome, focusable};
    let (mut app, key) = app();
    let renderer = crate::grid::test_renderer();
    let row = |app: &App| {
        let clip = app.project().clip(TrackId(1), 0).unwrap();
        let line = crate::inspector::message_line::of_selection(
            app.project(),
            &app.clip_view.editor,
            key,
            clip,
        );
        let fields = Fields {
            track: TrackId(1),
            slot: 0,
            drafts: &app.drafts.values,
            errors: &app.drafts.errors,
            controls: app.controls(),
        };
        let selected = selected(app, TrackId(1), 0);
        let mut element = bar(
            app.project(),
            key,
            &fields,
            line.as_ref(),
            selected.as_ref(),
        );
        let mut tree = Tree::new(&element);
        let node = element.as_widget_mut().layout(
            &mut tree,
            &renderer,
            &layout::Limits::new(Size::ZERO, Size::new(800.0, 100.0)),
        );
        let mut count = focusable::count();
        element.as_widget_mut().operate(
            &mut tree,
            Layout::new(&node),
            &renderer,
            &mut iced::advanced::widget::operation::black_box(&mut count),
        );
        let Outcome::Some(count) = count.finish() else {
            panic!("count finishes")
        };
        (
            line.map(|l| (l.editable, l.text())),
            count.total,
            node.size(),
        )
    };
    let height = crate::style::detail::CONTROL_HEIGHT;
    let mut states = Vec::new();
    // Nothing; the Target's play lane; its first hit; m2's header; play and stop together.
    states.push(row(&app));
    lanes::select(&mut app, key, 0, false);
    states.push(row(&app));
    app.clip_view.editor.select_hit(
        &app.project().clip(TrackId(1), 0).unwrap().clone(),
        key,
        Some(0),
    );
    states.push(row(&app));
    lanes::select(&mut app, key, 3, false);
    states.push(row(&app));
    lanes::select(&mut app, key, 0, false);
    app.clip_view.editor.shift_down = true;
    lanes::select(&mut app, key, 1, true);
    states.push(row(&app));
    let summary: Vec<_> = states
        .iter()
        .map(|(line, inputs, _)| (line.clone(), *inputs))
        .collect();
    assert_eq!(
        summary,
        [
            (Some((true, "/all".to_owned())), 1),
            (Some((false, "/all/trig/play".to_owned())), 0),
            (Some((false, "/all/trig/play".to_owned())), 0),
            (
                Some((true, "/all/trig/gain lfo sine 0.2 1.0 4s".to_owned())),
                1
            ),
            (None, 0),
        ]
    );
    for (_, _, size) in &states {
        assert_eq!(size.height, height, "{states:?}");
    }
}
