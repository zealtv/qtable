//! The boxed picker: iced's `pick_list` for the closed face, and a list of our own keeping, so that
//! the keyboard works while it is open, as in every other menu (`menu_keys`): Up and Down step and
//! stop at the ends, from the chosen option; Return chooses; Escape closes and changes nothing;
//! any other plain key does nothing at all. Cmd, Ctrl and Alt chords pass.
//!
//! iced's own list hears no keys, and `pick_list` keeps its open list to itself. So the face here is
//! never opened: this widget holds what is open and draws iced's list over the window itself. iced
//! gives an open list each event before the window, so a key taken here never reaches the key gate,
//! a mapped key or a selected number box.
use super::double_click::Press;
use super::menu::step;
use iced::advanced::widget::{Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::overlay::menu;
use iced::widget::{PickList, pick_list};
use iced::{
    Element, Event, Font, Length, Padding, Pixels, Rectangle, Renderer, Size, Theme, Vector, mouse,
    touch,
};
use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    /// Key presses an open list kept that the app has not heard of yet, and when.
    static KEPT: RefCell<VecDeque<(Key, Instant)>> = const { RefCell::new(VecDeque::new()) };
    /// The press that last closed an open list.
    static PRESSED_SHUT: Cell<Option<Press>> = const { Cell::new(None) };
    /// How often `close_open` was called. A list stays open as long as the count it opened at stands.
    static CLOSED: Cell<u32> = const { Cell::new(0) };
}

/// The press that last closed an open list: as with a menu, one after it may make a double click of it.
pub(crate) fn pressed_shut() -> Option<Press> {
    PRESSED_SHUT.get()
}

/// Closes whichever list is open and chooses nothing, once the set has changed under it.
pub(crate) fn close_open() {
    CLOSED.set(CLOSED.get().wrapping_add(1));
}

#[cfg(test)]
pub(crate) fn forget_press() {
    PRESSED_SHUT.set(None);
}

/// How long the app may take to hear of a press.
const HEARD: Duration = Duration::from_secs(1);

/// Notes a key press that an open list keeps from the app.
pub(crate) fn keep_key(key: &Key) {
    let press = (key.clone(), crate::gesture_clock::now());
    KEPT.with_borrow_mut(|kept| kept.push_back(press));
}

/// Whether an open list kept the press of `key` the app hears of now. The app hears of every press, after
/// the widgets have, and acts on Escape and Tab even when a field took them. iced runs the widgets
/// and the app on one thread, and tells the app of keys in their order, but the widgets may have had
/// several before the app hears of the first: so a press is known by its key, not by a count. One
/// nothing took (`ignored`) was not kept, and one the app never heard of goes in time, rather than
/// swallow a later Escape.
pub(crate) fn kept_key(key: &Key, ignored: bool) -> bool {
    let now = crate::gesture_clock::now();
    KEPT.with_borrow_mut(|kept| {
        kept.retain(|(_, at)| now.saturating_duration_since(*at) < HEARD);
        let found = kept.iter().position(|(kept, _)| !ignored && kept == key);
        found.map(|at| kept.drain(..=at)).is_some()
    })
}

type OnSelect<'a, T, M> = Rc<dyn Fn(T) -> M + 'a>;

pub(crate) struct Picker<'a, T, M>
where
    T: ToString + PartialEq + Clone,
{
    /// Never open, so it only draws the face and takes the Cmd wheel.
    face: PickList<'a, T, Rc<[T]>, T, M>,
    options: Rc<[T]>,
    selected: Option<T>,
    on_select: OnSelect<'a, T, M>,
    padding: Padding,
    text_size: Pixels,
    font: Font,
    menu_class: menu::StyleFn<'a, Theme>,
    /// What the face's style reads: whether the list is open.
    opened: Rc<Cell<bool>>,
    /// Which control this is, however alike another one's options are.
    owner: u64,
}

impl<'a, T, M> Picker<'a, T, M>
where
    T: ToString + PartialEq + Clone + 'a,
    M: Clone + 'a,
{
    pub(crate) fn new(
        options: impl Borrow<[T]>,
        selected: Option<T>,
        on_select: impl Fn(T) -> M + 'a,
        (font, text_size, padding): (Font, Pixels, Padding),
        style: impl Fn(pick_list::Status) -> pick_list::Style + 'a,
        menu_style: impl Fn(&Theme) -> menu::Style + 'a,
    ) -> Self {
        let options: Rc<[T]> = options.borrow().into();
        let on_select: OnSelect<'a, T, M> = Rc::new(on_select);
        let opened = Rc::new(Cell::new(false));
        let (chooses, open) = (on_select.clone(), opened.clone());
        let face = pick_list(options.clone(), selected.clone(), move |option| {
            chooses(option)
        })
        .font(font)
        .text_size(text_size)
        .padding(padding)
        .handle(pick_list::Handle::None)
        .style(move |_, status| {
            style(match status {
                _ if open.get() => pick_list::Status::Opened { is_hovered: false },
                status => status,
            })
        });
        Self {
            face,
            options,
            selected,
            on_select,
            padding,
            text_size,
            font,
            menu_class: Box::new(menu_style),
            opened,
            owner: 0,
        }
    }

    pub(crate) fn owner(mut self, owner: u64) -> Self {
        self.owner = owner;
        self
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.face = self.face.width(width);
        self
    }

    pub(crate) fn placeholder(mut self, placeholder: String) -> Self {
        self.face = self.face.placeholder(placeholder);
        self
    }

    pub(crate) fn padding(mut self, padding: Padding) -> Self {
        self.padding = padding;
        self.face = self.face.padding(padding);
        self
    }

    /// The height of the face's line; the list's rows keep their own.
    pub(crate) fn line(mut self, height: f32) -> Self {
        let height = iced::widget::text::LineHeight::Absolute(Pixels(height));
        self.face = self.face.text_line_height(height);
        self
    }

    fn chosen(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.options.iter().position(|option| option == selected)
    }

    fn face(&self) -> &(dyn Widget<M, Theme, Renderer> + 'a) {
        &self.face
    }
}

/// One option in the open list.
#[derive(Clone)]
struct Row {
    index: usize,
    label: String,
}

impl std::fmt::Display for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// What iced's list says of the pointer.
enum Pointed {
    At(usize),
    Chose(usize),
}

#[derive(Default)]
struct State {
    open: bool,
    /// Whose list it is.
    owner: u64,
    /// What `CLOSED` was as it opened.
    closed: u32,
    /// The options as they were when the list opened, and the chosen one.
    rows: Vec<Row>,
    chosen: Option<usize>,
    /// The highlighted row, which the pointer and the keyboard both move.
    at: Option<usize>,
    /// The same, lent to iced's list for as long as one is built.
    lent: Option<usize>,
    list: menu::State,
}

impl<'a, T, M> Widget<M, Theme, Renderer> for Picker<'a, T, M>
where
    T: ToString + PartialEq + Clone + 'a,
    M: Clone + 'a,
{
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.face())]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.children[0].diff(self.face());
        // An undo, or a new selection, can put another control where this one was.
        let state = tree.state.downcast_mut::<State>();
        if state.open {
            let labels = state.rows.iter().map(|row| row.label.as_str());
            let same = labels.eq(self.options.iter().map(ToString::to_string));
            state.open = same
                && self.chosen() == state.chosen
                && self.owner == state.owner
                && CLOSED.get() == state.closed;
        }
    }
    fn size(&self) -> Size<Length> {
        self.face().size()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.face.layout(&mut tree.children[0], renderer, limits)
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
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. })
        ) {
            if cursor.is_over(layout.bounds()) {
                let state = tree.state.downcast_mut::<State>();
                let labels = self.options.iter().map(ToString::to_string).enumerate();
                state.rows = labels.map(|(index, label)| Row { index, label }).collect();
                state.chosen = self.chosen();
                state.owner = self.owner;
                state.closed = CLOSED.get();
                state.at = state.chosen;
                state.open = true;
                shell.capture_event();
                shell.request_redraw();
            }
            return;
        }
        self.face.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.face()
            .mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        self.opened.set(tree.state.downcast_ref::<State>().open);
        self.face().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }
    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        if !state.open {
            return None;
        }
        state.lent = state.at;
        // A box may be narrower than what its list offers, which would then break over two lines.
        let face = super::measure::Face {
            size: self.text_size,
            font: self.font,
            shaping: iced::advanced::text::Shaping::default(),
        };
        let words = self.options.iter().map(ToString::to_string);
        let widest = words
            .map(|word| super::measure::width_kept(&word, face))
            .fold(0.0, f32::max);
        let widest = (widest + self.padding.left + self.padding.right).ceil();
        let list = menu::Menu::new(
            &mut state.list,
            &state.rows,
            &mut state.lent,
            |row| Pointed::Chose(row.index),
            Some(&|row| Pointed::At(row.index)),
            &self.menu_class,
        )
        .width(layout.bounds().width.max(widest))
        .padding(self.padding)
        .font(self.font)
        .text_size(self.text_size)
        .overlay(
            layout.position() + translation,
            *viewport,
            layout.bounds().height,
            Length::Shrink,
        );
        Some(overlay::Element::new(Box::new(Open {
            list,
            options: &self.options,
            on_select: &*self.on_select,
            open: &mut state.open,
            at: &mut state.at,
        })))
    }
}

/// The open list over the window.
struct Open<'b, T, M> {
    list: overlay::Element<'b, Pointed, Theme, Renderer>,
    options: &'b [T],
    on_select: &'b dyn Fn(T) -> M,
    open: &'b mut bool,
    at: &'b mut Option<usize>,
}

impl<T: Clone, M> Open<'_, T, M> {
    fn choose(&mut self, index: usize, shell: &mut Shell<'_, M>) {
        if let Some(option) = self.options.get(index) {
            shell.publish((self.on_select)(option.clone()));
            *self.open = false;
        }
    }

    /// Bring a stepped-to row into sight, in the middle where it can be. iced's list takes no scroll
    /// operation and doesn't say where it is, so this wheels it to the top and then down.
    fn reveal(
        &mut self,
        index: usize,
        layout: Layout<'_>,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
    ) {
        let view = layout.bounds();
        let Some(rows) = layout.children().next().map(|rows| rows.bounds().height) else {
            return;
        };
        if rows <= view.height {
            return;
        }
        let row = rows / self.options.len() as f32;
        let down = (row * (index as f32 + 0.5) - view.height / 2.0).clamp(0.0, rows - view.height);
        for y in [rows, -down] {
            let wheel = Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y },
            });
            self.list.as_overlay_mut().update(
                &wheel,
                layout,
                mouse::Cursor::Available(view.center()),
                renderer,
                clipboard,
                &mut Shell::new(&mut Vec::new()),
            );
        }
    }
}

impl<T: Clone, M> overlay::Overlay<M, Theme, Renderer> for Open<'_, T, M> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        self.list.as_overlay_mut().layout(renderer, bounds)
    }
    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
    ) {
        // Closed by an earlier event of the same batch: the rest are the window's.
        if !*self.open {
            return;
        }
        let pressed = match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                if modifiers.control() || modifiers.alt() || modifiers.logo() {
                    return;
                }
                keep_key(key);
                match key.as_ref() {
                    Key::Named(Named::Escape) => *self.open = false,
                    Key::Named(Named::Enter) => {
                        if let Some(index) = *self.at {
                            self.choose(index, shell);
                        }
                    }
                    Key::Named(named @ (Named::ArrowUp | Named::ArrowDown)) => {
                        *self.at = step(self.options.len(), *self.at, named == Named::ArrowDown);
                        if let Some(index) = *self.at {
                            self.reveal(index, layout, renderer, clipboard);
                        }
                    }
                    _ => {}
                }
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(touch::Event::FingerPressed { .. }) => true,
            _ => false,
        };
        // As with our own menus, a press anywhere else only closes the list.
        if pressed && !cursor.is_over(layout.bounds()) {
            *self.open = false;
            PRESSED_SHUT.set(cursor.position().map(Press::now));
            shell.capture_event();
            shell.request_redraw();
            return;
        }
        let mut pointed = Vec::new();
        let mut inner = Shell::new(&mut pointed);
        let mut update = |event: &Event| {
            self.list
                .as_overlay_mut()
                .update(event, layout, cursor, renderer, clipboard, &mut inner);
        };
        // A press chooses the row under a pointer that has not moved since the keyboard did.
        if pressed && let Some(position) = cursor.position() {
            update(&Event::Mouse(mouse::Event::CursorMoved { position }));
        }
        update(event);
        if inner.is_event_captured() {
            shell.capture_event();
        }
        if inner.is_layout_invalid() {
            shell.invalidate_layout();
        }
        shell.request_redraw_at(inner.redraw_request());
        for pointed in pointed {
            match pointed {
                Pointed::At(index) => *self.at = Some(index),
                Pointed::Chose(index) => {
                    self.choose(index, shell);
                    PRESSED_SHUT.set(cursor.position().map(Press::now));
                }
            }
        }
    }
    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.list
            .as_overlay()
            .mouse_interaction(layout, cursor, renderer)
    }
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        self.list
            .as_overlay()
            .draw(renderer, theme, style, layout, cursor);
    }
}

impl<'a, T, M> From<Picker<'a, T, M>> for Element<'a, M>
where
    T: ToString + PartialEq + Clone + 'a,
    M: Clone + 'a,
{
    fn from(picker: Picker<'a, T, M>) -> Self {
        Self::new(picker)
    }
}

#[cfg(test)]
mod tests;
