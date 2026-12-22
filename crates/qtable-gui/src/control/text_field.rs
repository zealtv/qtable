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
//! `withhold_text` is the place for a later per-field input filter (2026-11-15, wants
//! Live's quiet rejection of invalid characters "at the level of the interface object"): it
//! sees each press before the input does. That filter is not built yet.
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::keyboard;
use iced::widget::{TextInput, text_input};
use iced::{Element, Event, Length, Pixels, Rectangle, Renderer, Size, Theme, Vector, alignment};

pub(crate) struct TextField<'a, M> {
    input: TextInput<'a, M>,
    on_enter: Option<M>,
    height: f32,
    padding: iced::Padding,
    lines: Option<LineKeys<M>>,
    value: text_input::Value,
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
pub(crate) type LinePaste<M> = std::rc::Rc<dyn Fn(&str, &str, &str) -> Option<M>>;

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
            value: text_input::Value::new(value),
        }
        .padding([2, 4])
    }
    pub(crate) fn id(mut self, id: impl Into<iced::widget::Id>) -> Self {
        self.input = self.input.id(id);
        self
    }
    pub(crate) fn on_input(mut self, on_input: impl Fn(String) -> M + 'a) -> Self {
        self.input = self.input.on_input(on_input);
        self
    }
    pub(crate) fn on_submit(mut self, message: M) -> Self {
        self.input = self.input.on_submit(message);
        self
    }
    /// Published right after `on_submit` when Enter submits the field. The app answers it by
    /// releasing the keyboard unless the value was rejected (2026-11-15: "I would like enter
    /// to release the field"). A field with no `on_submit` never publishes it.
    pub(crate) fn on_enter(mut self, message: M) -> Self {
        self.on_enter = Some(message);
        self
    }
    /// Makes the field a line of a stack, answering `keys` itself while focused.
    pub(crate) fn lines(mut self, keys: LineKeys<M>) -> Self {
        self.lines = Some(keys);
        self
    }
    pub(crate) fn font(mut self, font: iced::Font) -> Self {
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
        self.input = self.input.size(size);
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

fn is_enter_press(event: &Event) -> bool {
    matches!(
        event,
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(keyboard::key::Named::Enter),
            ..
        })
    )
}

impl<M: Clone> Widget<M, Theme, Renderer> for TextField<'_, M> {
    // The inner input's tag, state and tree stand in for this widget's, so code that reads a
    // field's `text_input::State` out of the tree (number_input, path_field) sees no wrapper.
    fn tag(&self) -> tree::Tag {
        Widget::<M, Theme, Renderer>::tag(&self.input)
    }
    fn state(&self) -> tree::State {
        Widget::<M, Theme, Renderer>::state(&self.input)
    }
    fn diff(&self, tree: &mut Tree) {
        Widget::<M, Theme, Renderer>::diff(&self.input, tree)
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
        if let Some(keys) = &self.lines
            && !shell.is_event_captured()
        {
            let state = tree
                .state
                .downcast_ref::<text_input::State<<Renderer as iced::advanced::text::Renderer>::Paragraph>>();
            if state.is_focused()
                && let Some(message) = keys
                    .answer(event, self.value.is_empty())
                    .or_else(|| keys.pasted(event, &self.value, state.cursor(), clipboard))
            {
                shell.publish(message);
                shell.capture_event();
                return;
            }
        }
        let withheld = withhold_text(event);
        let captured = shell.is_event_captured();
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
        if let Some(message) = &self.on_enter
            && !captured
            && shell.is_event_captured()
            && is_enter_press(event)
        {
            shell.publish(message.clone());
        }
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
