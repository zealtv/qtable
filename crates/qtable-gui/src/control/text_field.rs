//! qtable's text field: iced's `TextInput` behind one thin wrapper, so a rule about what a
//! field accepts lives here and not at each call site.
//!
//! The one rule today: a key pressed with the command modifier (Cmd, or Ctrl off the Mac) never
//! types its character. iced 0.14's `text_input` inserts the event's `text` whatever the
//! modifiers, so Cmd-S typed an `s` and Cmd-, a `,` (v3.9 tour, 2026-11-15, steps 7, 8,
//! 12 and 13). The wrapper hands the inner input the same press with its `text` removed. Its
//! own handling by key (Cmd-A, -C, -V, -X, and on macOS Cmd with the arrows or Backspace) works
//! from the key and modifiers, so it keeps working. The press stays uncaptured unless the input
//! handled it as one of those, so it reaches the window's shortcut path (`shortcuts.rs`).
//!
//! A field that is one line of a stack (a block of message lines, 2026-12-21) also answers
//! four keys itself while it holds the keyboard (`LineKeys`): Shift-Return adds a line, where
//! iced's input would submit as for Return; Up and Down, which the input ignores, move to the
//! line above or below; Backspace in an empty line removes it. A key with no message given
//! goes on as before. It answers a paste of several lines too, which iced's input would join
//! into one (decided 2026-12-22): the stack takes them as lines. A paste of one line is the
//! input's own.
//!
//! A field that takes message text also offers what may be typed at its caret (`completing`,
//! 2026-12-27): `completion` holds the list and answers its keys, and this wrapper tells it of
//! each edit and lends it the caret.
//!
//! Several keys may come in one frame, before the app has heard of the first and built the field again
//! (2026-12-27). So what a key publishes is made of the text the keys before it left (`on_submit_text`,
//! `lines`), a row typed from the list goes into the input at once (`catch_up`), and the list's keys are
//! answered here, in their order, once one has gone to the input. After a key that hands over to the app
//! (a submit, a line key, Tab) the rest of the frame's keys are dropped: where they belong isn't built
//! yet, and the text here is no longer theirs.
//!
//! `withhold_text` is the place for a later per-field input filter (2026-11-15, wants
//! Live's quiet rejection of invalid characters "at the level of the interface object"): it
//! sees each press before the input does. That filter is not built yet.
use super::completion::{self, Completing};
use super::measure::Face;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::keyboard;
use iced::widget::{TextInput, text_input};
use iced::{Element, Event, Length, Pixels, Rectangle, Renderer, Size, Theme, Vector, alignment};
use std::cell::RefCell;
use std::rc::Rc;

pub(crate) struct TextField<'a, M> {
    input: TextInput<'a, M>,
    on_enter: Option<M>,
    height: f32,
    padding: iced::Padding,
    lines: Option<Rc<OfText<'a, LineKeys<M>>>>,
    on_submit: Option<Rc<OfText<'a, M>>>,
    /// Whether a key press has come since the app last built the field.
    heard: bool,
    /// Whether one of them handed over to the app.
    handed: bool,
    value: text_input::Value,
    on_input: Option<Rc<dyn Fn(String) -> M + 'a>>,
    /// The text the input last published, until the wrapper has seen it.
    typed: Rc<RefCell<Option<String>>>,
    face: Face,
    completing: Option<Completing<'a, M>>,
}

type Input = text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>;

/// Something made of the text a field holds.
pub(super) type OfText<'a, T> = dyn Fn(&str) -> T + 'a;

/// What an offer is typed with: the field's own parts.
struct Typed<'b, 'a, M> {
    completing: &'b Completing<'a, M>,
    input: &'b mut Input,
    value: &'b mut text_input::Value,
    on_input: &'b (dyn Fn(String) -> M + 'a),
}

impl<'a, M> completion::Host<'a, M> for Typed<'_, 'a, M> {
    fn completing(&self) -> &Completing<'a, M> {
        self.completing
    }
    fn line(&self) -> Option<String> {
        self.input.is_focused().then(|| self.value.to_string())
    }
    fn put(&mut self, line: &str, caret: usize, shell: &mut Shell<'_, M>) {
        if line != self.value.to_string() {
            shell.publish((self.on_input)(line.to_owned()));
        }
        *self.value = text_input::Value::new(line);
        let before = text_input::Value::new(&line[..caret]).len();
        self.input.move_cursor_to(before);
    }
}

/// What a line of a stack publishes for the keys it answers itself (module docs). `None`
/// leaves that key to the input and the window, as in any field.
#[derive(Clone)]
pub(crate) struct LineKeys<M> {
    /// Shift-Return.
    pub(crate) add: Option<M>,
    /// Up: the line above.
    pub(crate) up: Option<M>,
    /// Down: the line below.
    pub(crate) down: Option<M>,
    /// Backspace in an empty line.
    pub(crate) remove: Option<M>,
    /// Cmd-V.
    pub(crate) paste: Option<LinePaste<M>>,
}

/// What a paste publishes, given the line's text before the caret (or the selection it replaces),
/// the clipboard's text, and the line's text after; None leaves the paste to the input.
pub(crate) type LinePaste<M> = Rc<dyn Fn(&str, &str, &str) -> Option<M>>;

impl<M> Default for LineKeys<M> {
    fn default() -> Self {
        Self {
            add: None,
            up: None,
            down: None,
            remove: None,
            paste: None,
        }
    }
}

impl<M: Clone> LineKeys<M> {
    /// The message `event` asks for, while the field holds the keyboard.
    fn answer(&self, event: &Event, empty: bool) -> Option<M> {
        use keyboard::key::Named;
        let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
            return None;
        };
        let keyboard::Key::Named(named) = key.as_ref() else {
            return None;
        };
        let plain = !modifiers.shift() && !modifiers.command() && !modifiers.alt();
        match named {
            Named::Enter if modifiers.shift() && !modifiers.command() && !modifiers.alt() => {
                self.add.clone()
            }
            Named::ArrowUp if plain => self.up.clone(),
            Named::ArrowDown if plain => self.down.clone(),
            Named::Backspace if plain && empty => self.remove.clone(),
            _ => None,
        }
    }

    /// The message a paste into a line holding `value` asks for, its caret or selection `cursor`.
    fn pasted(
        &self,
        event: &Event,
        value: &text_input::Value,
        cursor: text_input::Cursor,
        clipboard: &dyn Clipboard,
    ) -> Option<M> {
        let Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            ..
        }) = event
        else {
            return None;
        };
        // The press iced's input pastes for.
        if key.to_latin(*physical_key) != Some('v') || !modifiers.command() || modifiers.alt() {
            return None;
        }
        let paste = self.paste.as_ref()?;
        let text = clipboard.read(iced::advanced::clipboard::Kind::Standard)?;
        let (start, end) = match cursor.state(value) {
            text_input::cursor::State::Index(at) => (at, at),
            text_input::cursor::State::Selection { start, end } => (start.min(end), start.max(end)),
        };
        let before = value.until(start).to_string();
        let after = value.select(end, value.len()).to_string();
        paste(&before, &text, &after)
    }
}

impl<'a, M: Clone + 'a> TextField<'a, M> {
    pub(crate) fn new(placeholder: &str, value: &str) -> Self {
        Self {
            input: text_input(placeholder, value),
            on_enter: None,
            height: crate::style::detail::CONTROL_HEIGHT,
            padding: [2, 4].into(),
            lines: None,
            on_submit: None,
            heard: false,
            handed: false,
            value: text_input::Value::new(value),
            on_input: None,
            typed: Rc::default(),
            face: Face::value(Pixels(crate::style::detail::TEXT_SIZE as f32)),
            completing: None,
        }
        .padding([2, 4])
    }
    pub(crate) fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.input = self.input.id(id);
        self
    }
    pub(crate) fn on_input(mut self, on_input: impl Fn(String) -> M + 'a) -> Self {
        let on_input: Rc<dyn Fn(String) -> M + 'a> = Rc::new(on_input);
        self.on_input = Some(on_input.clone());
        let typed = self.typed.clone();
        self.input = self.input.on_input(move |text| {
            typed.replace(Some(text.clone()));
            on_input(text)
        });
        self
    }
    pub(crate) fn on_submit(mut self, message: M) -> Self {
        self.input = self.input.on_submit(message);
        self
    }
    /// `on_submit`, of the text the field holds as it is submitted.
    pub(crate) fn on_submit_text(mut self, message: impl Fn(&str) -> M + 'a) -> Self {
        self.on_submit = Some(Rc::new(message));
        self
    }
    /// Published right after `on_submit` when Enter submits the field. The app answers it by
    /// releasing the keyboard unless the value was rejected (2026-11-15: "I would like enter
    /// to release the field"). A field with no `on_submit` never publishes it.
    pub(crate) fn on_enter(mut self, message: M) -> Self {
        self.on_enter = Some(message);
        self
    }
    /// Makes the field a line of a stack, answering `keys` of its text itself while focused.
    pub(crate) fn lines(mut self, keys: impl Fn(&str) -> LineKeys<M> + 'a) -> Self {
        self.lines = Some(Rc::new(keys));
        self
    }
    /// Offers what may be typed at the caret, as it is typed.
    pub(crate) fn completing(mut self, completing: Option<Completing<'a, M>>) -> Self {
        self.completing = completing;
        self
    }
    pub(crate) fn font(mut self, font: iced::Font) -> Self {
        self.face.font = font;
        self.input = self.input.font(font);
        self
    }
    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.input = self.input.width(width);
        self
    }
    pub(crate) fn padding(mut self, padding: impl Into<iced::Padding>) -> Self {
        self.padding = padding.into();
        self.input = self.input.padding(self.padding);
        let height = self.height;
        self.height(height)
    }
    /// Fix the full field height, including padding, independently of the font size.
    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self.input = self
            .input
            .line_height(iced::widget::text::LineHeight::Absolute(Pixels(
                (height - self.padding.y()).max(0.0),
            )));
        self
    }
    pub(crate) fn size(mut self, size: impl Into<Pixels>) -> Self {
        self.face.size = size.into();
        self.input = self.input.size(self.face.size);
        self
    }
    pub(crate) fn align_x(mut self, alignment: impl Into<alignment::Horizontal>) -> Self {
        self.input = self.input.align_x(alignment);
        self
    }
    pub(crate) fn style(
        mut self,
        style: impl Fn(&Theme, text_input::Status) -> text_input::Style + 'a,
    ) -> Self {
        self.input = self.input.style(style);
        self
    }
    /// The input's own layout, which also takes the value to lay out (`NumberInput` uses it).
    pub(crate) fn layout_value(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
        value: Option<&text_input::Value>,
    ) -> layout::Node {
        self.input.layout(tree, renderer, limits, value)
    }

    /// Hands the open list a key press that iced's overlay left to the field; whether the list took it.
    fn offer(
        &mut self,
        tree: &mut Tree,
        press: (&keyboard::Key, keyboard::Modifiers),
        shell: &mut Shell<'_, M>,
    ) -> bool {
        let (Some(completing), Some(on_input)) = (&self.completing, &self.on_input) else {
            return false;
        };
        let Tree {
            state, children, ..
        } = tree;
        let list = children[0].state.downcast_mut::<completion::State>();
        let mut line = Typed {
            completing,
            input: state.downcast_mut(),
            value: &mut self.value,
            on_input: &**on_input,
        };
        let took = list.press(press, &mut line, shell);
        list.tell(completing, shell);
        took
    }

    /// Gives the input the row that was typed from the list, which it has no other way to take before the
    /// app builds it again: as if it were committed over all its text. The app was told of it then.
    fn catch_up(
        &mut self,
        tree: &mut Tree,
        (layout, cursor): (Layout<'_>, mouse::Cursor),
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        viewport: &Rectangle,
    ) {
        let list = tree.children.first_mut();
        if !list.is_some_and(|list| list.state.downcast_mut::<completion::State>().take_ahead()) {
            return;
        }
        let input = tree.state.downcast_mut::<Input>();
        let held = input.cursor().state(&self.value);
        input.select_all();
        let text = iced::advanced::input_method::Event::Commit(self.value.to_string());
        let mut told = Vec::new();
        Widget::<M, Theme, Renderer>::update(
            &mut self.input,
            tree,
            &Event::InputMethod(text),
            layout,
            cursor,
            renderer,
            clipboard,
            &mut Shell::new(&mut told),
            viewport,
        );
        self.typed.take();
        let input = tree.state.downcast_mut::<Input>();
        match held {
            text_input::cursor::State::Index(at) => input.move_cursor_to(at),
            text_input::cursor::State::Selection { start, end } => input.select_range(start, end),
        }
    }

    /// Tells the list of what the input just did, for `completing`.
    fn follow(&mut self, tree: &mut Tree, shell: &mut Shell<'_, M>) {
        let typed = self.typed.take();
        let edited = typed.is_some();
        if let Some(typed) = typed {
            self.value = text_input::Value::new(&typed);
        }
        let Some(completing) = &self.completing else {
            return;
        };
        let Tree {
            state, children, ..
        } = tree;
        let list = children[0].state.downcast_mut::<completion::State>();
        let input = state.downcast_ref::<Input>();
        if edited || list.is_open() {
            let caret = match input.cursor().state(&self.value) {
                text_input::cursor::State::Index(_) if input.is_focused() => {
                    Some(caret_of(input, &self.value))
                }
                _ => None,
            };
            list.follow(completing, &self.value.to_string(), caret, edited);
        }
        list.tell(completing, shell);
        let line = input.is_focused().then(|| self.value.to_string());
        let at = (line.as_deref()).map(|line| (line, caret_of(input, &self.value)));
        list.tell_word(completing, at, shell);
    }

    /// The state of the list, held beside the inner input's own.
    fn list(&self) -> Option<Tree> {
        self.completing.as_ref().map(|_| Tree {
            tag: tree::Tag::of::<completion::State>(),
            state: tree::State::new(completion::State::default()),
            children: Vec::new(),
        })
    }
}

/// The press the inner input should see: Cmd held (and not Alt, which a Windows AltGr press
/// also reports with Ctrl) removes the typed text and nothing else. `None` leaves the event as is.
fn withhold_text(event: &Event) -> Option<Event> {
    let Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key,
        physical_key,
        location,
        modifiers,
        text: Some(_),
        repeat,
    }) = event
    else {
        return None;
    };
    (modifiers.command() && !modifiers.alt()).then(|| {
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: modified_key.clone(),
            physical_key: *physical_key,
            location: *location,
            modifiers: *modifiers,
            text: None,
            repeat: *repeat,
        })
    })
}

/// The byte of `value` that the caret stands before; a selection's moving end is its caret.
fn caret_of(input: &Input, value: &text_input::Value) -> usize {
    let at = match input.cursor().state(value) {
        text_input::cursor::State::Index(at) => at,
        text_input::cursor::State::Selection { end, .. } => end,
    };
    value.until(at).to_string().len()
}

/// Whether `event` is ⌘?, wherever the keyboard has its ?, and Shift goes with it on most.
fn asks(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            modified_key,
            modifiers,
            repeat: false,
            ..
        }) if modified_key.as_ref() == keyboard::Key::Character("?")
            && modifiers.difference(keyboard::Modifiers::SHIFT) == keyboard::Modifiers::COMMAND
    )
}

fn is_enter_press(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            ..
        })
    )
}

impl<'a, M: Clone + 'a> Widget<M, Theme, Renderer> for TextField<'a, M> {
    // The inner input's tag, state and tree stand in for this widget's, so code that reads a
    // field's `text_input::State` out of the tree (number_input, path_field) sees no wrapper.
    fn tag(&self) -> tree::Tag {
        Widget::<M, Theme, Renderer>::tag(&self.input)
    }
    fn state(&self) -> tree::State {
        Widget::<M, Theme, Renderer>::state(&self.input)
    }
    fn diff(&self, tree: &mut Tree) {
        Widget::<M, Theme, Renderer>::diff(&self.input, tree);
        if self.completing.is_some() != (tree.children.len() == 1) {
            tree.children = self.children();
        }
    }
    fn children(&self) -> Vec<Tree> {
        self.list().into_iter().collect()
    }
    fn size(&self) -> Size<Length> {
        Widget::<M, Theme, Renderer>::size(&self.input)
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        Widget::<M, Theme, Renderer>::layout(&mut self.input, tree, renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        Widget::<M, Theme, Renderer>::operate(&mut self.input, tree, layout, renderer, operation)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let captured = shell.is_event_captured();
        let focused = !captured && tree.state.downcast_ref::<Input>().is_focused();
        let press = match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if focused => {
                Some((key, *modifiers))
            }
            _ => None,
        };
        if focused {
            use iced::advanced::input_method::Event::{Commit, Preedit};
            let composed = matches!(event, Event::InputMethod(Preedit(..) | Commit(_)));
            let types = press.is_some() || composed;
            if self.handed && types {
                shell.capture_event();
                return;
            }
            self.catch_up(tree, (layout, cursor), renderer, clipboard, viewport);
        }
        if press.is_some()
            && asks(event)
            && let Some(completing) = &self.completing
        {
            let caret = caret_of(tree.state.downcast_ref(), &self.value);
            if let Some(message) = completing.ask(&self.value.to_string(), caret) {
                shell.publish(message);
                shell.capture_event();
                self.handed = true;
                return;
            }
        }
        if let Some(press) = press {
            // The first of a frame has been by the list already. One scrolled out of sight takes none.
            if std::mem::replace(&mut self.heard, true)
                && viewport.intersection(&layout.bounds()).is_some()
                && self.offer(tree, press, shell)
            {
                return;
            }
            if let Some(keys) = &self.lines {
                let keys = keys(&self.value.to_string());
                let cursor = tree.state.downcast_ref::<Input>().cursor();
                if let Some(message) = keys
                    .answer(event, self.value.is_empty())
                    .or_else(|| keys.pasted(event, &self.value, cursor, clipboard))
                {
                    shell.publish(message);
                    shell.capture_event();
                    self.handed = true;
                    return;
                }
            }
            if let Some(submit) = &self.on_submit
                && is_enter_press(event)
            {
                let message = submit(&self.value.to_string());
                let input = std::mem::replace(&mut self.input, text_input("", ""));
                self.input = input.on_submit(message);
            }
        }
        let withheld = withhold_text(event);
        Widget::<M, Theme, Renderer>::update(
            &mut self.input,
            tree,
            withheld.as_ref().unwrap_or(event),
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        // The input captures Enter only when it is focused and has an `on_submit` to publish.
        if !captured && shell.is_event_captured() && is_enter_press(event) {
            self.handed = true;
            if let Some(message) = &self.on_enter {
                shell.publish(message.clone());
            }
        }
        self.handed |= press.is_some_and(|(key, modifiers)| {
            let chord = modifiers.control() || modifiers.alt() || modifiers.logo();
            !chord && *key == keyboard::Key::Named(keyboard::key::Named::Tab)
        });
        self.follow(tree, shell);
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        Widget::<M, Theme, Renderer>::draw(
            &self.input,
            tree,
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        )
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        Widget::<M, Theme, Renderer>::mouse_interaction(
            &self.input,
            tree,
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        if let (Some(completing), Some(on_input)) = (&self.completing, &self.on_input) {
            let Tree {
                state, children, ..
            } = tree;
            let bounds = layout.bounds();
            let text = layout.children().next()?.bounds();
            // Scrolled out of sight, it has nothing to hang a list by.
            viewport.intersection(&bounds)?;
            let typed = Typed {
                completing,
                input: state.downcast_mut(),
                value: &mut self.value,
                on_input: &**on_input,
            };
            let (bounds, text, face) = (bounds + translation, text + translation, self.face);
            let place = |line: &str, word: usize, caret: usize| {
                // The field scrolls its text to keep the caret in sight.
                let to = |end: usize| super::measure::width(&line[..end], face);
                let scrolled = (to(caret) + 5.0 - text.width).max(0.0);
                let x = (text.x + to(word) - scrolled).max(bounds.x);
                Some(Rectangle {
                    x,
                    width: 0.0,
                    ..bounds
                })
            };
            return completion::overlay(children[0].state.downcast_mut(), typed, place);
        }
        Widget::<M, Theme, Renderer>::overlay(
            &mut self.input,
            tree,
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, M: Clone + 'a> From<TextField<'a, M>> for Element<'a, M> {
    fn from(field: TextField<'a, M>) -> Self {
        Element::new(field)
    }
}

#[cfg(test)]
mod tests;
