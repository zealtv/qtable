//! The boxed picker: iced's `pick_list` for the closed face, and a list of our own keeping, so that
//! the keyboard works while it is open, as in every other menu (`menu_keys`): Up and Down step and
//! stop at the ends, from the chosen option; Return chooses; Escape closes and changes nothing;
//! any other plain key does nothing at all. Cmd, Ctrl and Alt chords pass.
//!
//! iced's own list hears no keys, and `pick_list` keeps its open list to itself. So the face here is
//! never opened: this widget holds what is open and draws the list over the window itself (`rows`). iced
//! gives an open list each event before the window, so a key taken here never reaches the key gate,
//! a mapped key or a selected number box.
use super::double_click::Press;
use super::menu::{panel_style, step};
use crate::control_focus::KeyIsTyped;
use iced::advanced::Renderer as _;
use iced::advanced::widget::{Operation, Tree, operation, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{PickList, Scrollable, pick_list, scrollable};
pub(crate) use rows::Extra;
use rows::{Look, Pointed, Row, Rows};

use iced::{
    Color, Element, Event, Font, Length, Padding, Pixels, Rectangle, Renderer, Size, Theme, Vector,
    mouse, touch,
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
    /// What each option's row has beside its name; empty where none has more.
    extras: Vec<Extra>,
    look: Look,
    /// What the face's style reads: whether the list is open.
    opened: Rc<Cell<bool>>,
    /// Which control this is, however alike another one's options are.
    owner: u64,
    /// Its options come and go by themselves, and an open list follows them (`follow`).
    live: bool,
    /// How far left of the face its list begins, for an arrow at the end of a field.
    left: f32,
    /// Down opens the list, as the control it is part of is selected.
    down: bool,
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
        (theme, lit): (super::Theme, Color),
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
            extras: Vec::new(),
            look: Look {
                theme,
                font,
                size: text_size,
                padding,
                lit,
            },
            opened,
            owner: 0,
            live: false,
            left: 0.0,
            down: false,
        }
    }

    /// For options that change by themselves, such as the addresses that pass a device: the list stays
    /// open as they do.
    pub(crate) fn live(mut self) -> Self {
        self.live = true;
        self
    }

    /// Begins the list `left` px to the left of the face, and makes it that much wider at least.
    pub(crate) fn left(mut self, left: f32) -> Self {
        self.left = left;
        self
    }

    /// Has Down open the list, unless a field has the keyboard.
    pub(crate) fn down(mut self, down: bool) -> Self {
        self.down = down;
        self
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
        self.look.padding = padding;
        self.face = self.face.padding(padding);
        self
    }

    /// The height of the face's line; the list's rows keep their own.
    pub(crate) fn line(mut self, height: f32) -> Self {
        let height = iced::widget::text::LineHeight::Absolute(Pixels(height));
        self.face = self.face.text_line_height(height);
        self
    }

    /// What each option's row has beside its name, in the options' order.
    pub(crate) fn extras(mut self, extras: Vec<Extra>) -> Self {
        self.extras = extras;
        self
    }

    fn rows(&self) -> impl Iterator<Item = Row> {
        let extras = self.extras.iter().cloned();
        let extras = extras.chain(std::iter::repeat(Extra::default()));
        let labels = self.options.iter().map(ToString::to_string);
        labels
            .zip(extras)
            .map(|(label, extra)| Row { label, extra })
    }

    fn chosen(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.options.iter().position(|option| option == selected)
    }

    fn open(&self, state: &mut State) {
        state.rows = self.rows().collect();
        state.list = None;
        state.width = 0.0;
        state.chosen = self.chosen();
        state.owner = self.owner;
        state.closed = CLOSED.get();
        state.at = state.chosen;
        state.open = true;
    }

    fn face(&self) -> &(dyn Widget<M, Theme, Renderer> + 'a) {
        &self.face
    }

    /// Brings an open list up to date with options that changed by themselves. Rows keep their places, so
    /// that none slips from under the pointer, and their notes read as they do now. While a row is lit
    /// nothing comes or goes, and an option that went is dimmed; while none is, new ones join at the end.
    fn follow(&self, state: &mut State) {
        let lit = state.at.is_some();
        let mut now: Vec<Option<Row>> = self.rows().map(Some).collect();
        state.rows.retain_mut(|row| {
            let same = |now: &Option<Row>| now.as_ref().is_some_and(|now| now.label == row.label);
            match now.iter().position(same).and_then(|at| now[at].take()) {
                Some(now) => *row = now,
                None if lit => row.extra.disabled = true,
                None => return false,
            }
            true
        });
        if !lit {
            state.rows.extend(now.into_iter().flatten());
        }
        let chosen = self.selected.as_ref().map(ToString::to_string);
        state.chosen = chosen.and_then(|chosen| state.rows.iter().position(|r| r.label == chosen));
    }
}

#[derive(Default)]
struct State {
    open: bool,
    /// Whose list it is.
    owner: u64,
    /// What `CLOSED` was as it opened.
    closed: u32,
    /// The rows as they were when the list opened, and the chosen one.
    rows: Vec<Row>,
    chosen: Option<usize>,
    /// The highlighted row, which the pointer and the keyboard both move.
    at: Option<usize>,
    /// The widest it has been since it opened: it never narrows under the pointer.
    width: f32,
    /// How far the list is scrolled.
    list: Option<Tree>,
    /// Whether the next Down is a field's (`KeyIsTyped`).
    typed: bool,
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
            state.open = self.owner == state.owner
                && CLOSED.get() == state.closed
                && (self.live
                    || state.rows.iter().cloned().eq(self.rows()) && self.chosen() == state.chosen);
        }
        if state.open && self.live {
            self.follow(state);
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
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        _: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.down {
            let state = tree.state.downcast_mut::<State>();
            let mut told = KeyIsTyped(state.typed);
            operation.custom(None, layout.bounds(), &mut told);
            state.typed = told.0;
        }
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
        if let Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::ArrowDown),
            modifiers: keyboard::Modifiers::NONE,
            ..
        }) = event
            && self.down
            && !shell.is_event_captured()
        {
            let state = tree.state.downcast_mut::<State>();
            if !state.typed && !state.open {
                self.open(state);
                shell.capture_event();
                shell.request_redraw();
            }
            return;
        }
        if matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(touch::Event::FingerPressed { .. })
        ) {
            if cursor.is_over(layout.bounds()) {
                self.open(tree.state.downcast_mut::<State>());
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
        let mut face = Rectangle::new(layout.position() + translation, layout.bounds().size());
        face.x -= self.left;
        face.width += self.left;
        // A box may be narrower than what its list offers, which would then break over two lines.
        state.width = state.width.max(self.look.width(&state.rows));
        let width = face.width.max(state.width);
        let list = Scrollable::new(Rows {
            rows: &state.rows,
            look: self.look,
            chosen: state.chosen,
            at: state.at,
        });
        let element: &dyn Widget<Pointed, Theme, Renderer> = &list;
        let tree = state.list.get_or_insert_with(|| Tree::new(element));
        tree.diff(element);
        Some(overlay::Element::new(Box::new(Open {
            list,
            tree,
            face,
            width,
            viewport: *viewport,
            rows: &state.rows,
            look: self.look,
            options: &self.options,
            live: self.live,
            on_select: &*self.on_select,
            open: &mut state.open,
            at: &mut state.at,
        })))
    }
}

/// The open list over the window.
struct Open<'b, T, M> {
    list: Scrollable<'b, Pointed, Theme, Renderer>,
    tree: &'b mut Tree,
    /// The closed face, which the list stands under, or over where there is more room.
    face: Rectangle,
    width: f32,
    viewport: Rectangle,
    rows: &'b [Row],
    look: Look,
    options: &'b [T],
    live: bool,
    on_select: &'b dyn Fn(T) -> M,
    open: &'b mut bool,
    at: &'b mut Option<usize>,
}

impl<T: ToString + Clone, M> Open<'_, T, M> {
    fn choose(&mut self, index: usize, shell: &mut Shell<'_, M>) {
        // The rows of a live list keep the places they opened in, whatever order the options have now.
        let option = if self.live {
            let row = self.rows.get(index).filter(|row| !row.extra.disabled);
            row.and_then(|row| self.options.iter().find(|o| o.to_string() == row.label))
        } else {
            self.options.get(index)
        };
        if let Some(option) = option {
            shell.publish((self.on_select)(option.clone()));
            *self.open = false;
        }
    }

    /// The row a step up or down lands on, past those that can't be chosen.
    fn stepped(&self, down: bool) -> Option<usize> {
        let free: Vec<usize> = (0..self.rows.len())
            .filter(|&row| !self.rows[row].extra.disabled)
            .collect();
        let from = self
            .at
            .and_then(|at| free.iter().position(|&row| row == at));
        step(free.len(), from, down).map(|at| free[at])
    }

    /// Brings a stepped-to row into sight, in the middle where it can be.
    fn reveal(&mut self, row: usize, layout: Layout<'_>, renderer: &Renderer) {
        let (from, to) = self.look.places(self.rows)[row];
        let mut scroll = To((from + to - layout.bounds().height) / 2.0);
        (self.list).operate(self.tree, layout, renderer, &mut scroll);
    }
}

/// Scrolls a list so that this stands at its top, or as near as its ends let it.
struct To(f32);

impl Operation for To {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
    fn scrollable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        view: Rectangle,
        all: Rectangle,
        _: Vector,
        state: &mut dyn operation::Scrollable,
    ) {
        let y = self.0.clamp(0.0, (all.height - view.height).max(0.0));
        state.scroll_to(scrollable::AbsoluteOffset {
            x: None,
            y: Some(y),
        });
    }
}

impl<T: ToString + Clone, M> overlay::Overlay<M, Theme, Renderer> for Open<'_, T, M> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let below = bounds.height - (self.face.y + self.face.height);
        let above = self.face.y;
        let room = Size::new(bounds.width - self.face.x, below.max(above));
        let limits = layout::Limits::new(Size::ZERO, room).width(self.width);
        let list = self.list.layout(self.tree, renderer, &limits);
        let down = if below > above {
            self.face.height
        } else {
            -list.size().height
        };
        list.move_to(self.face.position() + Vector::new(0.0, down))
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
                        *self.at = self.stepped(named == Named::ArrowDown);
                        if let Some(index) = *self.at {
                            self.reveal(index, layout, renderer);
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
        let bounds = layout.bounds();
        (self.list).update(
            self.tree, event, layout, cursor, renderer, clipboard, &mut inner, &bounds,
        );
        if inner.is_event_captured() {
            shell.capture_event();
        }
        if inner.is_layout_invalid() {
            shell.invalidate_layout();
        }
        shell.request_redraw_at(inner.redraw_request());
        for pointed in pointed {
            match pointed {
                Pointed::At(row) => *self.at = row,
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
        (self.list).mouse_interaction(self.tree, layout, cursor, &self.viewport, renderer)
    }
    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        let bounds = layout.bounds();
        let panel = panel_style(&self.look.theme);
        let quad = renderer::Quad {
            bounds,
            border: panel.border,
            ..renderer::Quad::default()
        };
        let ground = panel.background.unwrap_or(Color::TRANSPARENT.into());
        renderer.fill_quad(quad, ground);
        (self.list).draw(self.tree, renderer, theme, style, layout, cursor, &bounds);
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

mod rows;
#[cfg(test)]
mod tests;
