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
    app_with(|_| {})
}

/// The messages fixture, changed by `edit` before the engine starts.
fn app_with(edit: impl FnOnce(&mut qtable_engine::model::Project)) -> (App, ClipKey) {
    let mut project = qtable_engine::file::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/messages.ron"),
    )
    .unwrap();
    edit(&mut project);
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
    // Shift for the characters a US Mac keyboard types with it, braces and quotes among them.
    let shifted = text.is_some_and(|t| t.chars().all(|c| "{}()\"_:<>?|~!@#$%^&*+".contains(c)));
    Event::Keyboard(keyboard::Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: if shifted {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        },
        text: text.map(Into::into),
        repeat: false,
    })
}

/// The bar as the clip editor builds it.
fn view(app: &App) -> iced::Element<'_, crate::inspector::Message> {
    let (track, slot) = (TrackId(1), 0);
    let open = open_key(app, track, slot).unwrap();
    let selected = selected(app, track, slot);
    let fields = Fields {
        track,
        slot,
        drafts: &app.drafts.values,
        errors: &app.drafts.errors,
        controls: app.controls(),
        automation: &app.snapshot.automation,
    };
    let line = crate::inspector::message_line::of_selection(
        app.project(),
        &app.clip_view.editor,
        open,
        app.project().clip(track, slot).unwrap(),
    );
    bar(
        app.project(),
        open,
        &fields,
        line.as_ref(),
        selected.as_ref(),
    )
}

/// The bar, kept across events like a window's widget tree.
#[derive(Default)]
struct Field {
    tree: Option<Tree>,
    /// What the system clipboard holds.
    clipboard: String,
}
/// A clipboard that holds text; nothing here writes to it.
struct TextClipboard(String);
impl iced::advanced::Clipboard for TextClipboard {
    fn read(&self, _: iced::advanced::clipboard::Kind) -> Option<String> {
        Some(self.0.clone())
    }
    fn write(&mut self, _: iced::advanced::clipboard::Kind, _: String) {}
}
/// Room for a block's stack of lines under the bar's first.
const SIZE: Size = Size::new(600.0, 400.0);
/// Where line `line` of a stack sits: a control's height and a line gap apart.
fn line_y(line: usize) -> f32 {
    line as f32 * (crate::style::detail::CONTROL_HEIGHT + crate::style::detail::BLOCK_LINE_GAP)
        + 10.0
}
impl Field {
    /// Runs `operation` over the bar as the window would run an app task's.
    fn operate(&mut self, app: &App, operation: &mut dyn iced::advanced::widget::Operation) {
        let renderer = crate::grid::test_renderer();
        let mut element = view(app);
        let tree = self.tree.get_or_insert_with(|| Tree::new(&element));
        tree.diff(&element);
        let node =
            element
                .as_widget_mut()
                .layout(tree, &renderer, &layout::Limits::new(Size::ZERO, SIZE));
        element
            .as_widget_mut()
            .operate(tree, Layout::new(&node), &renderer, operation);
    }
    /// The line of the stack that holds the keyboard.
    fn focused_line(&mut self, app: &App) -> Option<usize> {
        use iced::advanced::widget::Operation as _;
        use iced::advanced::widget::operation::{Outcome, focusable};
        let mut find = focusable::find_focused();
        self.operate(
            app,
            &mut iced::advanced::widget::operation::black_box(&mut find),
        );
        let Outcome::Some(id) = find.finish() else {
            return None;
        };
        let draft = super::key(TrackId(1), 0);
        (0..qtable_engine::model::MAX_MESSAGE_LINES)
            .find(|&line| crate::block_lines::input_id(draft, line) == id)
    }
    fn event(&mut self, app: &mut App, event: Event, point: Point) {
        let renderer = crate::grid::test_renderer();
        let (messages, captured) = {
            let mut element = view(app);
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
                &mut TextClipboard(self.clipboard.clone()),
                &mut shell,
                &Rectangle::with_size(SIZE),
            );
            let captured = shell.is_event_captured();
            (messages, captured)
        };
        for message in messages {
            // A line key's task moves the keyboard to a line, as the window runs it.
            let line = match &message {
                crate::inspector::Message::Lines(_, _, line) => Some(*line),
                _ => None,
            };
            let task = crate::update::update(app, crate::messages::Message::Inspector(message));
            // A refused paste asks for no move.
            if let Some(line) = line.filter(|_| task.units() > 0) {
                let id = crate::block_lines::input_id(super::key(TrackId(1), 0), line);
                let mut focus =
                    iced::advanced::widget::operation::focusable::focus::<()>(id.clone());
                self.operate(app, &mut focus);
                let mut end =
                    iced::advanced::widget::operation::text_input::move_cursor_to_end::<()>(id);
                self.operate(app, &mut end);
            }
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
    /// Click into line `line` of the field, past its label and any dim Path.
    fn click_line(&mut self, app: &mut App, line: usize) {
        let at = Point::new(400.0, line_y(line));
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            self.event(app, Event::Mouse(event), at);
        }
    }
    /// Shift-Return, as the window sends it.
    fn shift_return(&mut self, app: &mut App) {
        let event = Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: Modifiers::SHIFT,
            text: Some("\r".into()),
            repeat: false,
        });
        self.event(app, event, Point::ORIGIN);
    }
    /// Cmd-V with `text` on the clipboard, as the window sends it.
    fn paste(&mut self, app: &mut App, text: &str) {
        self.clipboard = text.to_owned();
        let held = |modifiers| Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers));
        self.event(app, held(Modifiers::COMMAND), Point::ORIGIN);
        let v = Key::Character("v".into());
        let (physical_key, location) = (
            keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            keyboard::Location::Standard,
        );
        let press = keyboard::Event::KeyPressed {
            key: v.clone(),
            modified_key: v.clone(),
            physical_key,
            location,
            modifiers: Modifiers::COMMAND,
            text: Some("v".into()),
            repeat: false,
        };
        let release = keyboard::Event::KeyReleased {
            key: v.clone(),
            modified_key: v,
            physical_key,
            location,
            modifiers: Modifiers::COMMAND,
        };
        self.event(app, Event::Keyboard(press), Point::ORIGIN);
        self.event(app, Event::Keyboard(release), Point::ORIGIN);
        self.event(app, held(Modifiers::NONE), Point::ORIGIN);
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
        automation: &app.snapshot.automation,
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
        automation: &app.snapshot.automation,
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

/// Decided 2026-12-14: with a Surface lane selected the row reads that lane's message out and
/// takes no typing, so Return adds no message lane; Escape clears the selection, and the field
/// is back to add one.
#[test]
fn return_adds_no_lane_while_a_surface_lane_is_selected_and_adds_one_after_escape() {
    let (mut app, key) = app();
    let mut field = Field::default();
    let before = messages(&app);
    // The Surface's play lane, by its header (row 0; the message lanes follow its two events).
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
/// a message lane selected; a read-out (none) for a Surface lane or hit; nothing (none) for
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
            automation: &app.snapshot.automation,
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
    // Nothing; the Surface's play lane; its first hit; m2's header; play and stop together.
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

/// The messages fixture with its output sending to `port`.
fn app_sending_to(port: u16) -> (App, ClipKey) {
    app_with(|project| {
        project.outputs[0]
            .output
            .as_mut()
            .expect("the fixture's output has a destination")
            .destination
            .port = port;
    })
}

/// The addresses `receiver` gets until `count` of them end in `suffix`, or `seconds` pass.
fn sent_to(
    receiver: &qtable_test_support::TestReceiver,
    suffix: &str,
    count: usize,
    seconds: u64,
) -> Vec<(String, Vec<qtable_engine::sent::OscType>)> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
    let mut found = Vec::new();
    while found.len() < count {
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        let Ok(batch) = receiver.wait_for_messages(1, left) else {
            break;
        };
        found.extend(
            batch
                .into_iter()
                .map(|(_, m)| (m.addr, m.args))
                .filter(|(addr, _)| addr.ends_with(suffix)),
        );
    }
    found
}

/// An expression typed through the real field, braces and brackets with Shift as a Mac keyboard
/// sends them, retypes a lane; its hits follow and each sends to a box picked from the set.
#[test]
fn an_expression_typed_into_the_real_message_field_sends_each_hit_to_a_picked_box() {
    let receiver = qtable_test_support::TestReceiver::bind().unwrap();
    let (mut app, key) = app_sending_to(receiver.addr().port());
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let before = shown(&app);
    assert_eq!(before, "/trig/gain lfo sine 0.2 1.0 4s");
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, before.chars().count());
    field.type_text(&mut app, "/{pick(0..48)}/debug/id 1");
    assert_eq!(
        app.drafts
            .values
            .get(&super::key(TrackId(1), 0))
            .map(String::as_str),
        Some("/{pick(0..48)}/debug/id 1"),
        "every key reached the field"
    );
    field.named(&mut app, Named::Enter, 1);
    assert!(app.drafts.errors.is_empty(), "{:?}", app.status.message());
    assert_eq!(
        messages(&app)[1],
        ("/{pick(0..48)}/debug/id 1".to_owned(), 2),
        "the lane's two hits follow"
    );
    assert_eq!(shown(&app), "/{pick(0..48)}/debug/id 1", "shown as typed");

    app.engine
        .execute(qtable_engine::engine::Command::LaunchClip {
            track: TrackId(1),
            slot: 0,
        })
        .unwrap();
    let sent = sent_to(&receiver, "/debug/id", 2, 5);
    assert_eq!(sent.len(), 2, "both hits sent: {sent:?}");
    for (address, arguments) in sent {
        let picked = address
            .strip_prefix("/all/")
            .and_then(|rest| rest.strip_suffix("/debug/id"))
            .and_then(|picked| picked.parse::<u32>().ok())
            .unwrap_or_else(|| panic!("{address} names no box"));
        assert!(picked <= 48, "{address}");
        assert_eq!(arguments, [qtable_engine::sent::OscType::Int(1)]);
    }
}

/// A refused expression keeps its draft, outlined, and the status bar alone says why, in the
/// parser's words.
#[test]
fn a_refused_expression_says_why_in_the_status_bar() {
    let (mut app, _) = app();
    let draft = super::key(TrackId(1), 0);
    for (typed, error) in [
        ("/{box}/cue", "Message: a plain value needs no braces: box"),
        (
            "/{0..49}/debug/id",
            "Message: braces in a message hold an expression: {pick(0..49)}",
        ),
        (
            "/cue {pik(1, 2)}",
            "Message: no function 'pik': pick, shuffle, step, rand, chance, min, max, clamp, scale, round, floor, ceil, int, float, abs, sin, cos, tan, sqrt, pow, exp, log, pi, mix, sign, not, ms, sec, beats, truepick, trueshuffle, truerand, truechance",
        ),
        ("/{pick(0.5, 1)}/id", "Message: an address can't take 0.5"),
    ] {
        let mut field = Field::default();
        let before = messages(&app);
        app.drafts.values.remove(&draft);
        app.drafts.errors.remove(&draft);
        field.click(&mut app);
        field.type_text(&mut app, typed);
        field.named(&mut app, Named::Enter, 1);
        assert_eq!(messages(&app), before, "{typed}: nothing changed");
        assert_eq!(
            app.drafts.values.get(&draft).map(String::as_str),
            Some(typed)
        );
        assert_eq!(
            app.drafts.errors.get(&draft).map(String::as_str),
            Some(error)
        );
        assert_eq!(app.status.message(), Some(error));
    }
}

/// A block typed through the real field: Shift-Return adds a line under the caret's and takes
/// the keyboard there, Up and Down move between lines, Backspace in an empty line removes it,
/// and nothing commits until Return, which retypes the lane whole as one undo step.
#[test]
fn shift_return_types_a_block_line_by_line_and_return_commits_it_as_one_step() {
    let (mut app, key) = app();
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let before = messages(&app);
    assert_eq!(before[1], ("/trig/gain lfo sine 0.2 1.0 4s".to_owned(), 2));
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.shift_return(&mut app);
    assert_eq!(
        field.focused_line(&app),
        Some(1),
        "the new line takes the keyboard"
    );
    field.type_text(&mut app, "/trig/note 1");
    field.shift_return(&mut app);
    field.type_text(&mut app, "-- then the fade");
    let block = "/trig/gain lfo sine 0.2 1.0 4s\n/trig/note 1\n-- then the fade";
    assert_eq!(shown(&app), block);
    field.named(&mut app, Named::ArrowUp, 1);
    assert_eq!(field.focused_line(&app), Some(1), "Up: the line above");
    field.shift_return(&mut app);
    assert_eq!(shown(&app).lines().count(), 4);
    assert_eq!(field.focused_line(&app), Some(2));
    field.named(&mut app, Named::Backspace, 1);
    assert_eq!(shown(&app), block, "Backspace in the empty line removed it");
    assert_eq!(field.focused_line(&app), Some(1));
    field.named(&mut app, Named::ArrowDown, 1);
    assert_eq!(field.focused_line(&app), Some(2), "Down: the line below");
    assert_eq!(
        messages(&app),
        before,
        "nothing commits while the block is typed"
    );

    field.named(&mut app, Named::Enter, 1);
    let after = messages(&app);
    assert_eq!(
        after[1],
        (block.to_owned(), 2),
        "the lane holds the block; its hits follow"
    );
    assert_eq!(after.len(), before.len());
    assert!(app.drafts.values.is_empty() && app.drafts.errors.is_empty());
    assert_eq!(shown(&app), block);

    app.engine
        .execute(qtable_engine::engine::Command::Undo)
        .unwrap();
    assert_eq!(
        messages(&app),
        before,
        "one undo step takes the whole block back"
    );
}

/// A paste of several lines into the Message field stays lines (decided 2026-12-22): they wait in
/// the stack as typed ones do, and Return makes a lane of them, or retypes the selected one, as one
/// undo step. Over a block's 16 lines nothing changes and the status bar says so.
#[test]
fn a_paste_of_several_lines_stays_lines_and_commits_as_one_step() {
    let (mut app, key) = app();
    let mut field = Field::default();
    let before = messages(&app);
    field.click(&mut app);
    field.paste(&mut app, "-- cue\r\n/cue/go 1\r\n\r\n/lights 2\r\n");
    let block = "-- cue\n/cue/go 1\n/lights 2";
    assert_eq!(shown(&app), block);
    assert_eq!(
        field.focused_line(&app),
        Some(2),
        "the caret ends the paste"
    );
    assert_eq!(messages(&app), before, "nothing commits before Return");
    field.named(&mut app, Named::Enter, 1);
    let after = messages(&app);
    assert_eq!(after.len(), before.len() + 1);
    assert_eq!(after.last().unwrap().0, block);
    app.engine
        .execute(qtable_engine::engine::Command::Undo)
        .unwrap();
    assert_eq!(messages(&app), before, "one step takes the lane back");
    event_editor::reconcile(&mut app);

    // Into a selected lane, at the caret.
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let mut field = Field::default();
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.paste(&mut app, "\n/b 1\n/c 2");
    let block = format!("{}\n/b 1\n/c 2", before[1].0);
    assert_eq!(shown(&app), block);

    // The 14 lines there is no room for change nothing, and say so.
    let many = vec!["/x"; 14].join("\n");
    field.shift_return(&mut app);
    let open = shown(&app);
    field.paste(&mut app, &many);
    assert_eq!(shown(&app), open);
    assert_eq!(
        app.status.message(),
        Some("Message: a block takes at most 16 lines; this paste makes 17")
    );
    assert_eq!(messages(&app), before);
    // Thirteen fill it.
    field.paste(&mut app, &many[3..]);
    assert_eq!(shown(&app).lines().count(), 16);
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(
        messages(&app)[1].0,
        format!("{block}\n{}", &many[3..]),
        "{:?}",
        app.status.message()
    );
    app.engine
        .execute(qtable_engine::engine::Command::Undo)
        .unwrap();
    assert_eq!(messages(&app), before, "one step takes the paste back");
    // One line pastes into its line, as in any field.
    event_editor::reconcile(&mut app);
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let mut field = Field::default();
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.paste(&mut app, " 5\n");
    assert_eq!(shown(&app), format!("{} 5", before[1].0));
}

/// A refused line keeps the block's draft, the status bar names the line, and only that line's
/// field is outlined. A fill group gets the hint a one-line message gets: a clip has no field
/// for new rows.
#[test]
fn a_refused_line_of_a_block_is_named_and_outlined_alone() {
    let (mut app, key) = app();
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let before = messages(&app);
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.shift_return(&mut app);
    field.type_text(&mut app, "/fan {1..3}");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(messages(&app), before, "nothing changed");
    let draft = super::key(TrackId(1), 0);
    let error = app.drafts.errors.get(&draft).expect("refused").clone();
    assert_eq!(
        error,
        "Message: Line 2: braces in a message hold an expression: {pick(1..3)}"
    );
    assert_eq!(app.status.message(), Some(error.as_str()));
    assert_eq!(
        shown(&app),
        "/trig/gain lfo sine 0.2 1.0 4s\n/fan {1..3}",
        "the draft stays to be put right"
    );
    let outlined: Vec<bool> = (0..2)
        .map(|line| crate::block_lines::refuses(Some(&error), line))
        .collect();
    assert_eq!(outlined, [false, true]);
    // Put right in place, on its own line, the block goes through.
    field.click_line(&mut app, 1);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, "{1..3}".len());
    field.type_text(&mut app, "2");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(
        messages(&app)[1].0,
        "/trig/gain lfo sine 0.2 1.0 4s\n/fan 2",
        "{:?}",
        app.status.message()
    );
}

/// A quote left open at a line's end is refused on that line, so two lines never become one
/// message, and a line nobody touched keeps the newline its String is stored with.
#[test]
fn an_open_quote_is_refused_on_its_line_and_an_untouched_line_keeps_its_newline() {
    let stored = "/say \"one\ntwo\"\n/b 1";
    let (mut app, key) = app_with(|project| {
        let clip = project.tracks[0].slots[0].clip.as_mut().unwrap();
        let lane = clip
            .lanes
            .iter_mut()
            .filter_map(|lane| match lane {
                Lane::Message(message) => Some(message),
                _ => None,
            })
            .nth(1)
            .unwrap();
        lane.block = qtable_engine::model::MessageBlock::parse(stored).unwrap();
    });
    let held = |app: &App| {
        app.project()
            .clip(TrackId(1), 0)
            .unwrap()
            .lanes
            .iter()
            .filter_map(Lane::message)
            .nth(1)
            .unwrap()
            .text()
    };
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    assert_eq!(shown(&app), "/say \"one␊two\"\n/b 1");
    field.click_line(&mut app, 1);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, 1);
    field.type_text(&mut app, "\"hello");
    field.shift_return(&mut app);
    field.type_text(&mut app, "world\" 3");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(held(&app), stored, "nothing changed");
    let error = "Message: Line 2: the quote before hello is never closed";
    assert_eq!(app.status.message(), Some(error));
    let draft = super::key(TrackId(1), 0);
    assert_eq!(
        app.drafts.errors.get(&draft).map(String::as_str),
        Some(error)
    );
    assert_eq!(shown(&app), "/say \"one␊two\"\n/b \"hello\nworld\" 3");
    // The two lines put right, the first goes back as it was stored.
    field.click_line(&mut app, 2);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, "world\" 3".len() + 1);
    field.type_text(&mut app, "\"");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(
        held(&app),
        "/say \"one\ntwo\"\n/b hello",
        "{:?}",
        app.status.message()
    );
}

/// The bar grows a line for each further line of a block, and the Message label stays by the
/// first.
#[test]
fn the_bar_grows_a_line_for_each_line_of_a_block() {
    let (mut app, key) = app();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    let renderer = crate::grid::test_renderer();
    let height = |app: &App| {
        let mut element = view(app);
        let mut tree = Tree::new(&element);
        element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, SIZE))
            .size()
            .height
    };
    let one = height(&app);
    assert_eq!(one, crate::style::detail::CONTROL_HEIGHT);
    app.drafts
        .values
        .insert(super::key(TrackId(1), 0), "/a 1\n/b 2\n-- three".to_owned());
    assert_eq!(height(&app), line_y(2) - 10.0 + one);
}

/// Gives track 1's Surface a parameter `gain`, a Float from 0 to 1, for a setter to write.
fn with_gain(project: &mut qtable_engine::model::Project) {
    use qtable_engine::model::*;
    let mut field = FieldDef::new(FieldKey("f1".into()), FieldType::Float, true);
    field.range = Some([0.0, 1.0]);
    let track = project.tracks.iter_mut().find(|t| t.id == TrackId(1));
    track
        .unwrap()
        .first_surface_mut_or_insert(&mut project.definitions, || DeviceId(90))
        .into_definition()
        .parameters
        .push(ParameterDef {
            key: EntryKey("gain".into()),
            name: "Gain".into(),
            path: OscAddress::Relative("/gain".into()),
            description: String::new(),
            fields: vec![field],
            send_mode: SendMode::Continuous,
            source: None,
        });
    project.seed_values();
}

/// A setter typed through the real field keeps its lane, alone or in a block, with no Path before
/// it, and the header reads it.
#[test]
fn a_setter_typed_into_the_real_message_field_makes_a_lane_that_shows_it() {
    let (mut app, key) = app_with(with_gain);
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.named(&mut app, Named::Backspace, 40);
    field.type_text(&mut app, "surface.gain += 0.1");
    field.named(&mut app, Named::Enter, 1);
    let held = |app: &App| messages(app)[1].0.clone();
    assert_eq!(
        held(&app),
        "surface.gain += 0.1",
        "{:?}",
        app.status.message()
    );
    assert_eq!(shown(&app), "surface.gain += 0.1");
    // A lane with no message stays the field's to type in.
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.shift_return(&mut app);
    field.type_text(&mut app, "/gain {surface.gain}");
    field.named(&mut app, Named::Enter, 1);
    assert_eq!(held(&app), "surface.gain += 0.1\n/gain {surface.gain}");
}

/// Each refusal of a setter says why after its line, outlines that line alone and keeps the text.
#[test]
fn a_refused_setter_marks_its_line() {
    for (typed, why) in [
        (
            "surface.gone = 1",
            "no parameter 'gone' on this track's Surface: ",
        ),
        ("surface.gain = loud", "surface.gain takes a number"),
        ("hit.n = 1", "hit.n can't be set"),
        (
            "surface.gain",
            "a setter needs an = and a value: surface.gain = 0.5",
        ),
        (
            "{surface.gain} = 1",
            "a setter takes no braces: surface.gain = 1",
        ),
    ] {
        let (mut app, key) = app_with(with_gain);
        let mut field = Field::default();
        lanes::select(&mut app, key, 3, false);
        event_editor::reconcile(&mut app);
        let before = messages(&app);
        field.click(&mut app);
        field.named(&mut app, Named::End, 1);
        field.shift_return(&mut app);
        field.type_text(&mut app, typed);
        field.named(&mut app, Named::Enter, 1);
        assert_eq!(messages(&app), before, "{typed}: nothing changed");
        let error = app.drafts.errors.get(&super::key(TrackId(1), 0)).cloned();
        let error = error.unwrap_or_else(|| panic!("{typed} is refused"));
        assert!(
            error.starts_with(&format!("Message: Line 2: {why}")),
            "{typed}: {error}"
        );
        assert_eq!(app.status.message(), Some(error.as_str()));
        assert!(shown(&app).ends_with(typed), "the draft stays");
        let outlined = [0, 1].map(|line| crate::block_lines::refuses(Some(&error), line));
        assert_eq!(outlined, [false, true]);
    }
}

/// A setter for a value the same clip's envelope drives is accepted, and the status bar says that
/// it takes the value over; one for another value says nothing.
#[test]
fn a_setter_over_the_clips_own_envelope_says_so() {
    use qtable_engine::model::*;
    let (mut app, key) = app_with(|project| {
        with_gain(project);
        let track = project
            .tracks
            .iter_mut()
            .find(|t| t.id == TrackId(1))
            .unwrap();
        let surface = track.devices.iter().find(|d| d.is_surface()).unwrap().id;
        let clip = track.slots[0].clip.as_mut().unwrap();
        clip.lanes.push(Lane::Envelope(AutomationEnvelope {
            target: ArgumentRef {
                device: DeviceRef::Chain(surface),
                parameter: ParameterKey("gain".into()),
                field: FieldKey("f1".into()),
            },
            points: vec![Breakpoint {
                time: BeatTime::ZERO,
                value: 0.5,
                curve: 0.0,
            }],
            region: None,
        }));
    });
    let mut field = Field::default();
    lanes::select(&mut app, key, 3, false);
    event_editor::reconcile(&mut app);
    field.click(&mut app);
    field.named(&mut app, Named::End, 1);
    field.shift_return(&mut app);
    field.type_text(&mut app, "surface.gain += 0.1");
    field.named(&mut app, Named::Enter, 1);
    assert!(messages(&app)[1].0.ends_with("\nsurface.gain += 0.1"));
    assert_eq!(
        app.status.message(),
        Some("This clip's envelope drives surface.gain; the setter overrides it")
    );
}

#[test]
fn no_path_stands_before_a_setter() {
    let (app, _) = app();
    let before = |line: &str| prefix(app.project(), TrackId(1), line).text();
    assert_eq!(before("/a 1"), "/all");
    assert_eq!(before(""), "/all");
    for line in [
        "surface.gain += 0.1",
        "path.box = 2",
        "var.box = 2",
        "-- note",
    ] {
        assert_eq!(before(line), "", "{line}");
    }
}
