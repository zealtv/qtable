//! Many lines of text to type in, the one such control of qtable's interface library.
//!
//! It is a widget of our own over the editor under iced's `text_editor` widget, not over that widget, which hides
//! where a letter stands and how far the text is scrolled (read in iced 0.14, 2027-01-01). `content` and
//! `held` hold the text, `keys` says what each key does to it, `steps` takes it back,
//! `draw` draws it.
//!
//! **It edits the text itself, as each event comes,** where other controls publish a message and the app makes the
//! change. Several keys may come in one frame, before the app has heard of the first, and a second key must act on
//! the text the first one left. The app keeps the `TallText`, lends it to the widget, and is told once of each
//! event that changed it (`on_change`).
//!
//! It knows nothing of what the text means.
use super::Theme;
use super::completion::{self, Completing};
use super::help::Source;
use crate::style::detail::TALL_TEXT_SIZE;
pub(crate) use colour::{Colour, Ink};
pub(crate) use content::TallText;
use draw::{Look, Page};
pub(crate) use held::plain_ends;
use iced::advanced::widget::{Id, Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer};
use iced::advanced::{InputMethod, input_method};
use iced::{
    Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Vector, keyboard,
    window,
};
pub(crate) use keys::{Press, takes};
pub(crate) use lit::Lit;
pub(crate) use pointed::{Letter, Pointed};
use state::{Drag, Keys, State};
use std::ops::Range;
use std::time::{Duration, Instant};

mod colour;
mod content;
mod draw;
mod held;
mod keys;
mod lit;
mod names;
mod pointed;
mod state;
mod steps;
#[cfg(test)]
mod tests;

/// The rows one notch of a wheel scrolls, and the points of a trackpad that make a row, as iced's editor has them.
const WHEEL_ROWS: f32 = 4.0;
const PIXELS_A_ROW: f32 = 4.0;
/// The points one notch scrolls sideways.
const WHEEL_ALONG: f32 = 40.0;
/// How long a pointer held above or below the page, selecting, waits for each row.
const DRAG_ROW: Duration = Duration::from_millis(50);

pub(crate) struct TallEditor<'a, M> {
    content: &'a TallText,
    theme: Theme,
    id: Option<Id>,
    of: u64,
    colour: Option<Colour>,
    inks: Vec<Ink>,
    edge: usize,
    marks: Vec<Mark>,
    lit: Vec<Lit>,
    completing: Option<Completing<'a, M>>,
    on_change: Option<M>,
    on_take: Option<M>,
    on_menu: Option<Box<OnMenu<'a, M>>>,
    placeholder: &'a str,
    quiet: bool,
    on_key: Option<Box<OnKey<'a, M>>>,
    on_point: Option<Box<pointed::OnPoint<'a, M>>>,
}

type OnMenu<'a, M> = dyn Fn(Point, Option<Letter>) -> M + 'a;
type OnKey<'a, M> = dyn Fn(Press<'_>) -> Option<M> + 'a;

/// `content`, to be typed in, filling the room it is given.
pub(crate) fn tall_text<'a, M>(theme: Theme, content: &'a TallText) -> TallEditor<'a, M> {
    TallEditor {
        content,
        theme,
        id: None,
        of: 0,
        colour: None,
        inks: vec![],
        edge: 0,
        marks: vec![],
        lit: vec![],
        completing: None,
        on_change: None,
        on_take: None,
        on_menu: None,
        placeholder: "",
        quiet: false,
        on_key: None,
        on_point: None,
    }
}

impl<'a, M> TallEditor<'a, M> {
    pub(crate) fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }
    /// Whose text this is. Where another's comes to stand in the same place, it starts without the keyboard and with no
    /// list open: what was typed on was meant for the one before.
    pub(crate) fn of(mut self, of: u64) -> Self {
        self.of = of;
        self
    }
    /// Gives parts of a line colours of their own: `colour` is asked about a line when it changes, or a line above it
    /// does, and answers with kinds, each a place among `inks`. It reads one line and knows of no other but
    /// by its [`edge`](Self::edge).
    pub(crate) fn colour(mut self, colour: Colour, inks: Vec<Ink>) -> Self {
        self.colour = Some(colour);
        self.inks = inks;
        self
    }
    /// How many bytes of white space every line opens with, for `colour`. Another has it asked about every line again.
    pub(crate) fn edge(mut self, edge: usize) -> Self {
        self.edge = edge;
        self
    }
    /// The lines marked from outside, in any order.
    pub(crate) fn marks(mut self, marks: Vec<Mark>) -> Self {
        self.marks = marks;
        self
    }
    /// The parts lit now, a later one over an earlier. They may change with every frame.
    pub(crate) fn lit(mut self, lit: Vec<Lit>) -> Self {
        self.lit = lit;
        self
    }
    /// Offers what may be typed at the caret in its line, as it is typed.
    pub(crate) fn completing(mut self, completing: Option<Completing<'a, M>>) -> Self {
        self.completing = completing;
        self
    }
    /// Published once for each event that changed the text.
    pub(crate) fn on_change(mut self, message: M) -> Self {
        self.on_change = Some(message);
        self
    }
    /// Asked first of every key the text is given. What it answers is published, and the key does nothing more.
    pub(crate) fn on_key(mut self, on_key: impl Fn(Press<'_>) -> Option<M> + 'a) -> Self {
        self.on_key = Some(Box::new(on_key));
        self
    }
    /// Published as the pointer comes to another letter, and as the caret does: the last to move is asked about.
    pub(crate) fn on_point(mut self, on_point: impl Fn(Source, Pointed) -> M + 'a) -> Self {
        self.on_point = Some(Box::new(on_point));
        self
    }
    /// Published at a right press, with where it was in the window and the letter under it. The press gives the text the keyboard, and keeps a
    /// selection it falls on.
    pub(crate) fn on_menu(mut self, on_menu: impl Fn(Point, Option<Letter>) -> M + 'a) -> Self {
        self.on_menu = Some(Box::new(on_menu));
        self
    }
    /// Shows while there is no text.
    pub(crate) fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }
    /// Takes no key and no press, and looks as it did, as while a menu is open over it.
    pub(crate) fn quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
    /// Published when a press gives the text the keyboard.
    pub(crate) fn on_take(mut self, message: M) -> Self {
        self.on_take = Some(message);
        self
    }
}

/// What a line is marked with, from outside. Each is a colour, where there is one.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Mark {
    pub(crate) line: usize,
    /// A bar at the window's edge of the line's number.
    pub(crate) bar: Option<Color>,
    /// A frame about the line, and its number in the same ink.
    pub(crate) outline: Option<Color>,
    /// A line under some of its bytes.
    pub(crate) under: Option<(Range<usize>, Color)>,
}

/// Told to a widget operation just before the focusable it is about, a page of text. That one keeps the keyboard after
/// a save, which a field gives up: one saves and types on. And where it goes from under the typing, what is typed on
/// is kept from the window (`key_gate.rs`).
pub(crate) struct KeepsKeys;

impl<M: Clone> Widget<M, iced::Theme, Renderer> for TallEditor<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State {
            of: self.of,
            ..State::default()
        })
    }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.of != self.of {
            state.start_over(self.of);
        }
    }
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let size = limits.max();
        let page = Page::new(Rectangle::with_size(size), &self.theme, 0.0);
        let mut held = self.content.hold();
        held.fit(page.view.size());
        held.paint(self.colour, self.edge, &self.inks);
        layout::Node::new(size)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let state = tree.state.downcast_mut::<State>();
        operation.custom(self.id.as_ref(), layout.bounds(), &mut KeepsKeys);
        operation.focusable(self.id.as_ref(), layout.bounds(), state);
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        if !shell.is_event_captured() {
            self.answer(tree, event, layout, cursor, clipboard, shell);
        }
        let bounds = layout.bounds();
        let over = cursor
            .position_over(bounds)
            .filter(|at| viewport.contains(*at));
        let state = tree.state.downcast_mut::<State>();
        self.point(state, event, bounds, over, shell);
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        _: &iced::Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let caret = state.keys.as_ref().is_some_and(Keys::shows_caret);
        let bounds = layout.bounds();
        let held = self.content.held();
        let page = Page::new(bounds, &self.theme, held.along());
        let look = Look {
            held: &held,
            page,
            theme: &self.theme,
            marks: &self.marks,
            lit: &self.lit,
            placeholder: self.placeholder,
            caret,
        };
        look.draw(renderer);
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        let names = self.names(state.keys.is_some())?;
        let bounds = layout.bounds();
        // Scrolled out of sight, it has nothing to hang a list by.
        viewport.intersection(&bounds)?;
        let page = Page::new(
            bounds + translation,
            &self.theme,
            self.content.held().along(),
        );
        let content = self.content;
        completion::overlay(&mut state.names, names, move |_, word, _| {
            let held = content.held();
            let line = held.caret().position.line;
            page.word(&held, line, word)
        })
    }
    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if cursor.is_over(layout.bounds()) {
            mouse::Interaction::Text
        } else {
            mouse::Interaction::None
        }
    }
}

impl<M: Clone> TallEditor<'_, M> {
    /// Does what `event` asks of the page.
    fn answer(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
    ) {
        let state = tree.state.downcast_mut::<State>();
        if self.quiet {
            // What began before the menu opened ends with it.
            state.drag = None;
            state.forming = None;
            if matches!(
                event,
                Event::Mouse(_) | Event::Keyboard(_) | Event::InputMethod(_)
            ) {
                return;
            }
        }
        let bounds = layout.bounds();
        let mut held = self.content.hold();
        let (revision, caret) = (held.revision, held.caret());
        let mut typed = true;
        let page = Page::new(bounds, &self.theme, held.along());
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                // A list that closed as another text came here is told of now.
                if let Some(names) = self.names(state.keys.is_some()) {
                    names.tell(&mut state.names, shell);
                }
                if let Some(keys) = &mut state.keys {
                    keys.now = *now;
                    if keys.window_has_them {
                        shell.request_redraw_at(keys.next());
                        if !self.quiet {
                            let forming = state.forming.as_ref();
                            shell.request_input_method(&InputMethod::Enabled {
                                cursor: page.beside(&held),
                                purpose: input_method::Purpose::Normal,
                                preedit: forming.map(input_method::Preedit::as_ref),
                            });
                        }
                    }
                }
                let Some(drag) = &mut state.drag else { return };
                let rows = drag.rows(&page);
                if rows == 0 {
                    return;
                }
                if now.saturating_duration_since(drag.scrolled) >= DRAG_ROW {
                    held.scroll(rows);
                    drag.select(&mut held, &page);
                    held.paint(self.colour, self.edge, &self.inks);
                    drag.scrolled = *now;
                }
                shell.request_redraw_at(drag.scrolled + DRAG_ROW);
                return;
            }
            Event::Window(event) => {
                let Some(keys) = &mut state.keys else { return };
                match event {
                    window::Event::Unfocused => keys.window_has_them = false,
                    window::Event::Focused => *keys = Keys::taken(),
                    _ => return,
                }
            }
            Event::Mouse(event) => match event {
                mouse::Event::ButtonPressed(mouse::Button::Left) => {
                    let Some(at) = cursor.position_over(bounds) else {
                        operation::Focusable::unfocus(state);
                        return;
                    };
                    let press = mouse::Click::new(at, mouse::Button::Left, state.last_press);
                    state.last_press = Some(press);
                    let in_text = page.in_text(at);
                    let first = match press.kind() {
                        mouse::click::Kind::Single => {
                            if state.shift && state.keys.is_some() {
                                held.drag(in_text);
                            } else {
                                held.press(in_text);
                            }
                            let caret = held.caret().position;
                            caret..caret
                        }
                        mouse::click::Kind::Double => held.word_at(in_text),
                        mouse::click::Kind::Triple => held.line_at(in_text),
                    };
                    if press.kind() != mouse::click::Kind::Single {
                        held.select(&first, &first);
                    }
                    state.drag = Some(Drag {
                        kind: press.kind(),
                        first,
                        at,
                        scrolled: Instant::now(),
                    });
                    if state.keys.is_none()
                        && let Some(message) = &self.on_take
                    {
                        shell.publish(message.clone());
                    }
                    state.keys = Some(Keys::taken());
                    shell.capture_event();
                }
                mouse::Event::ButtonPressed(mouse::Button::Right) => {
                    let (Some(on_menu), Some(at)) = (&self.on_menu, cursor.position_over(bounds))
                    else {
                        return;
                    };
                    if !held.selects(page.in_text(at)) {
                        held.press(page.in_text(at));
                    }
                    if state.keys.is_none()
                        && let Some(message) = &self.on_take
                    {
                        shell.publish(message.clone());
                    }
                    state.keys = Some(Keys::taken());
                    let letter = page.view.contains(at).then(|| held.under(page.in_text(at)));
                    let letter = letter.flatten().map(|at| Letter {
                        line: at.line,
                        column: at.column,
                        caret: false,
                    });
                    shell.publish(on_menu(at, letter));
                    shell.capture_event();
                }
                mouse::Event::ButtonReleased(mouse::Button::Left) => {
                    state.drag = None;
                    return;
                }
                mouse::Event::CursorMoved { .. } => {
                    let (Some(drag), Some(at)) = (&mut state.drag, cursor.land().position()) else {
                        return;
                    };
                    drag.at = at;
                    drag.select(&mut held, &page);
                }
                mouse::Event::WheelScrolled { delta } if cursor.is_over(bounds) => {
                    let (along, rows) = match delta {
                        mouse::ScrollDelta::Lines { x, y } => (-x * WHEEL_ALONG, -y * WHEEL_ROWS),
                        mouse::ScrollDelta::Pixels { x, y } => (-x, -y / PIXELS_A_ROW),
                    };
                    held.scroll_along(along);
                    let rows = rows + state.wheel;
                    state.wheel = rows.fract();
                    held.scroll(rows as i32);
                    shell.capture_event();
                }
                _ => return,
            },
            Event::InputMethod(event) => {
                if state.keys.is_none() {
                    return;
                }
                match event {
                    input_method::Event::Opened | input_method::Event::Closed => {
                        state.forming = None;
                    }
                    input_method::Event::Preedit(text, selection) => {
                        state.forming = Some(input_method::Preedit {
                            content: text.clone(),
                            selection: selection.clone(),
                            text_size: Some(Pixels(TALL_TEXT_SIZE)),
                        });
                    }
                    input_method::Event::Commit(text) => {
                        state.forming = None;
                        state.keys = Some(Keys::taken());
                        keys::perform(keys::Ask::Type(text.clone()), &mut held, clipboard);
                    }
                }
                shell.capture_event();
            }
            Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                state.shift = modifiers.shift();
                return;
            }
            Event::Keyboard(event) => {
                let Some((press, text)) = keys::press(event).filter(|_| state.keys.is_some())
                else {
                    return;
                };
                if state.names.is_open()
                    && let Some(mut names) = self.names(true)
                {
                    drop(held);
                    if state
                        .names
                        .press((press.key, press.modifiers), &mut names, shell)
                    {
                        state.keys = Some(Keys::taken());
                        names.tell(&mut state.names, shell);
                        return;
                    }
                    held = self.content.hold();
                }
                let answer = self.on_key.as_ref().and_then(|on_key| on_key(press));
                if let Some(message) = answer {
                    shell.publish(message);
                } else {
                    let ask = keys::ask(press, text).filter(|ask| keys::can(ask, &held));
                    let Some(ask) = ask else {
                        return;
                    };
                    state.keys = (ask != keys::Ask::LetGo).then(Keys::taken);
                    typed = !matches!(ask, keys::Ask::Undo | keys::Ask::Redo);
                    keys::perform(ask, &mut held, clipboard);
                }
                super::picker::keep_key(press.key);
                shell.capture_event();
            }
            _ => return,
        }
        // Now, not at the next layout: none may come before the page is drawn.
        held.paint(self.colour, self.edge, &self.inks);
        if held.revision == revision {
            if held.caret() != caret {
                held.steps.close();
            }
        } else if let Some(message) = &self.on_change {
            shell.publish(message.clone());
        }
        let edited = typed && held.revision != revision;
        drop(held);
        if let Some(names) = self.names(state.keys.is_some()) {
            names.follow(&mut state.names, edited, shell);
        }
        shell.request_redraw();
    }
}

impl<'a, M: Clone + 'a> From<TallEditor<'a, M>> for Element<'a, M> {
    fn from(editor: TallEditor<'a, M>) -> Self {
        Element::new(editor)
    }
}
