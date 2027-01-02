//! A page with the keyboard, behind the window's key gate and in front of the app: each press goes to the widgets,
//! then to the app with word of whether they took it.
use super::*;
use crate::app::App;
use crate::drafts::DraftKey;
use crate::messages::Message;
use qtable_engine::engine::Engine;

struct Window {
    app: App,
    text: TallText,
    tree: Tree,
}

const AT: Point = Point::new(60.0, 12.0);

impl Window {
    /// A page with the keyboard, over a set whose tempo has typing that isn't committed: Tab would commit it, and
    /// Escape drop it.
    fn typing() -> Self {
        let engine = Engine::new(crate::files::new_project()).expect("engine starts");
        let mut window = Self {
            app: App::new(engine, String::new(), None),
            text: TallText::new("ab"),
            tree: Tree::empty(),
        };
        window.send(Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        )));
        let _ = crate::update::update(&mut window.app, Message::TempoChanged("93".into()));
        window
    }

    fn with<T>(
        &mut self,
        act: impl FnOnce(&mut Element<'_, Message>, &mut Tree, Layout<'_>) -> T,
    ) -> T {
        let page = tall_text(self.app.theme, &self.text);
        let mut element = crate::view::keyed(&self.app, page.into());
        self.tree.diff(&element);
        let limits = layout::Limits::new(Size::ZERO, SIZE);
        let renderer = crate::grid::test_renderer();
        let node = (element.as_widget_mut()).layout(&mut self.tree, &renderer, &limits);
        act(&mut element, &mut self.tree, Layout::new(&node))
    }

    /// The units of work the app began for it.
    fn send(&mut self, event: Event) -> usize {
        let (said, status) = self.with(|element, tree, layout| {
            let mut said = vec![];
            let mut shell = Shell::new(&mut said);
            element.as_widget_mut().update(
                tree,
                &event,
                layout,
                mouse::Cursor::Available(AT),
                &crate::grid::test_renderer(),
                &mut Board::default(),
                &mut shell,
                &Rectangle::with_size(SIZE),
            );
            let status = shell.event_status();
            (said, status)
        });
        let heard = crate::window_event(event, status);
        (said.into_iter().chain(heard))
            .map(|message| crate::update::update(&mut self.app, message).units())
            .sum()
    }

    fn press(&mut self, key: Key, modifiers: Modifiers, text: &str) -> usize {
        self.send(pressed(key, modifiers, Some(text)))
    }

    fn undo(&mut self, repeat: bool) {
        let mut event = pressed(Key::Character("z".into()), Modifiers::COMMAND, Some("z"));
        if let Event::Keyboard(keyboard::Event::KeyPressed { repeat: held, .. }) = &mut event {
            *held = repeat;
        }
        self.send(event);
    }

    fn tempo_is_unsaved(&self) -> bool {
        self.app.pending_field == Some(DraftKey::Tempo)
    }
}

#[test]
fn no_key_the_page_takes_does_anything_behind_it() {
    let mut window = Window::typing();
    window.press(Key::Named(Named::Space), Modifiers::NONE, " ");
    window.press(Key::Character("0".into()), Modifiers::NONE, "0");
    window.press(Key::Character("b".into()), Modifiers::NONE, "b");
    window.press(Key::Named(Named::Tab), Modifiers::NONE, "\t");
    window.press(Key::Named(Named::Enter), Modifiers::NONE, "\r");
    assert!(window.app.fast_poll_until.is_none(), "nothing plays");
    assert!(window.tempo_is_unsaved(), "Tab commits nothing");
    let focus = window.app.focus;
    window.press(Key::Character("1".into()), Modifiers::ALT, "¡");
    assert!(window.app.focus == focus || cfg!(not(target_os = "macos")));
    assert!(
        window.text.text().contains("0b  \n"),
        "{:?}",
        window.text.text()
    );
    window.press(Key::Named(Named::Escape), Modifiers::NONE, "\u{1b}");
    assert!(window.tempo_is_unsaved(), "Escape drops nothing");
    // The keys given back, the same ones are the app's.
    window.press(Key::Named(Named::Escape), Modifiers::NONE, "\u{1b}");
    assert!(!window.tempo_is_unsaved());
    window.press(Key::Named(Named::Space), Modifiers::NONE, " ");
    assert!(window.app.fast_poll_until.is_some());
}

#[test]
fn a_save_types_nothing_saves_and_leaves_the_page_the_keys() {
    let mut window = Window::typing();
    window.app.path = Some("set.ron".into());
    let text = window.text.text();
    assert!(window.press(Key::Character("s".into()), Modifiers::COMMAND, "s") > 0);
    assert!(
        !window.tempo_is_unsaved(),
        "the save commits what was typed elsewhere"
    );
    assert_eq!(window.text.text(), text);
    window.operate(&mut crate::shortcuts::ReleaseSaved::default());
    window.press(Key::Character("x".into()), Modifiers::NONE, "x");
    assert_ne!(window.text.text(), text);
    // What a pane that opens over the page does takes them.
    let text = window.text.text();
    window.operate(&mut operation::focusable::unfocus::<()>());
    window.press(Key::Character("x".into()), Modifiers::NONE, "x");
    assert_eq!(window.text.text(), text);
}

impl Window {
    fn operate(&mut self, operation: &mut dyn Operation) {
        self.with(|element, tree, layout| {
            let renderer = crate::grid::test_renderer();
            (element.as_widget_mut()).operate(tree, layout, &renderer, operation);
        });
    }
}

#[test]
fn a_mapped_key_is_typing_while_the_page_has_the_keyboard() {
    let text = TallText::new("");
    let mut tree = Tree::empty();
    let mut said = vec![];
    for focused in [false, true] {
        let mut element = crate::control::key_gate::key_gate(
            tall_text::<&str>(LIVE_DARK, &text),
            |_, _, _, _| true,
            |_| "mapped",
            true,
            None,
            None,
            Default::default(),
            None,
        );
        tree.diff(&element);
        let renderer = crate::grid::test_renderer();
        let limits = layout::Limits::new(Size::ZERO, SIZE);
        let node = (element.as_widget_mut()).layout(&mut tree, &renderer, &limits);
        let key = Key::Character("a".into());
        let press = pressed(key, Modifiers::NONE, Some("a"));
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        for event in [click, press].iter().skip(usize::from(!focused)) {
            element.as_widget_mut().update(
                &mut tree,
                event,
                Layout::new(&node),
                mouse::Cursor::Available(AT),
                &renderer,
                &mut Board::default(),
                &mut Shell::new(&mut said),
                &Rectangle::with_size(SIZE),
            );
        }
        assert_eq!(said, ["mapped"]);
        assert_eq!(text.text(), if focused { "a" } else { "" });
    }
}

#[test]
fn the_one_who_lends_the_text_is_asked_first() {
    let text = TallText::new("ab");
    let mut window = Window::typing();
    window.text = text;
    let asked = std::cell::Cell::new(0);
    let answer = |press: Press<'_>| {
        asked.set(asked.get() + 1);
        let applies = *press.key == Key::Named(Named::Enter) && press.modifiers.command();
        (applies && !press.repeat).then_some("apply")
    };
    let mut said = vec![];
    for (key, modifiers) in [
        (Key::Named(Named::Enter), Modifiers::COMMAND),
        (Key::Character("c".into()), Modifiers::NONE),
    ] {
        let mut element: Element<'_, &str> =
            tall_text(LIVE_DARK, &window.text).on_key(answer).into();
        window.tree = Tree::new(&element);
        let renderer = crate::grid::test_renderer();
        let limits = layout::Limits::new(Size::ZERO, SIZE);
        let node = (element.as_widget_mut()).layout(&mut window.tree, &renderer, &limits);
        let press = pressed(key, modifiers, Some("c"));
        let click = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
        for event in [click, press] {
            element.as_widget_mut().update(
                &mut window.tree,
                &event,
                Layout::new(&node),
                mouse::Cursor::Available(AT),
                &renderer,
                &mut Board::default(),
                &mut Shell::new(&mut said),
                &Rectangle::with_size(SIZE),
            );
        }
    }
    assert_eq!((said, asked.get()), (vec!["apply"], 2));
    assert_eq!(window.text.text().len(), 3);
}

#[test]
fn undo_is_the_text_s_while_it_has_a_step_left_and_then_the_app_s() {
    let mut window = Window::typing();
    window.press(Key::Character("s".into()), Modifiers::COMMAND, "s");
    assert!(
        window.app.engine.can_undo(),
        "the tempo is a step of the app's"
    );
    let text = window.text.text();
    for letter in ["x", "y"] {
        window.press(Key::Character(letter.into()), Modifiers::NONE, letter);
        window.press(Key::Named(Named::ArrowLeft), Modifiers::NONE, "");
    }
    window.undo(false);
    assert_ne!(window.text.text(), text);
    // Held, it takes back every step of the text and stops there.
    for _ in 0..5 {
        window.undo(true);
        assert!(window.app.engine.can_undo());
    }
    assert_eq!(window.text.text(), text);
    window.undo(false);
    assert!(!window.app.engine.can_undo());
    assert_eq!(window.text.text(), text);
}
