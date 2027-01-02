//! Window keyboard gate: mapped keys run before widgets, except in a focused field.
//! Uses the rendered widget tree, so clicking into an untouched number or rename field
//! protects it just as typing a draft does. Policy and engine commands stay with the client.
//! It also hands the next key to the selected control, by `ControlFocus` alone, when no field and no
//! menu has the keyboard. Return and Escape let go of a number box, so that Space, shortcuts and
//! mapped keys work, and the next digit or arrow is still the box's: the gate gives it the keyboard
//! before the key goes to the widgets, once. A slider or dial has no box to give it to, so a digit
//! nothing took opens one over it (`on_number`); its canvas takes the arrows itself (decided
//! 2026-12-23, after Live).
//! A selected pad or button takes Return, and a split button Down, but not while a field has the keyboard,
//! whatever gave it to the field: the gate tells the controls so before the key goes to them.
//! A press outside the field that has the keyboard takes it away, and one that leaves the selected
//! box and selects nothing else ends its selection, so a box that looks selected takes the keys.
//! The field itself may never hear of that press: a `Stack` hands on nothing once something has
//! taken the event, so a press the grid takes stops there. The gate therefore takes the keys away
//! itself, and the window's focus check, made at the release, sets what was typed.
//! A page of text may go from under the typing with no press: a controller launches another clip, which the Detail View
//! then shows. What is typed on was meant for the text, and as the window's it would stop the set (Space) or delete a clip
//! (Delete). So the gate drops the keys the text would have taken, until a press or a `PAUSE` in the typing. What takes the
//! keys on purpose says so (`HandOver`), and so does what gives them to a field (`HandBack`): the key that did it, held
//! on, isn't the field's.
//! As the root widget, it also reports the window pointer before any scrollable translates it, and lets no
//! widget hear of the second press of a double click whose first one shrank the `shrinking` area away from
//! under the pointer (`Pointer::fell_through`).
use super::map_layer::Shown;
use crate::control_focus::KeyIsTyped;
use iced::advanced::widget::{Operation, Tree, operation::Focusable, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{Event as KeyEvent, Key, Modifiers};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Vector, mouse};
use std::time::{Duration, Instant};

/// Typing that stops for this long is over, and the next key is the window's: longer than most leave between two
/// letters, shorter than it takes to look up and press Space.
const PAUSE: Duration = Duration::from_secs(1);

/// What the gate keeps from one view to the next.
#[derive(Default)]
struct State {
    /// When a page of text last took a key, or one was dropped in its stead, with no press since.
    typed: Option<Instant>,
    /// The key that is down gave a field the keys: its repeats are nobody's.
    spent: bool,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn key_gate<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    captures: impl Fn(&Key, &Key, Modifiers, bool) -> bool + 'a,
    on_key: impl Fn(KeyInput) -> M + 'a,
    // Whether the selected number box may take keys: false while a menu holds the keyboard.
    returns_to_box: bool,
    // The number a digit, minus or point starts at a selected control that shows no box for it.
    on_number: Option<Box<OnNumber<'a, M>>>,
    // Published once a press has left the selected number box, after what the press itself did.
    on_leave_box: Option<M>,
    pointer: super::pointer::Pointer,
    // The scrollable that a press on it may shrink.
    shrinking: Option<iced::advanced::widget::Id>,
) -> Element<'a, M> {
    Element::new(Gate {
        returns_to_box,
        on_number,
        on_leave_box,
        content: content.into(),
        captures: Box::new(captures),
        on_key: Box::new(on_key),
        pointer,
        shrinking,
    })
}

/// A key event as the gate saw it: iced's unmodified `key`, the Shift-applied `modified_key`.
#[derive(Clone, Debug)]
pub(crate) struct KeyInput {
    pub key: Key,
    pub modified_key: Key,
    pub modifiers: Modifiers,
    pub pressed: bool,
    pub repeat: bool,
}

type OnNumber<'a, M> = dyn Fn(&str) -> M + 'a;
type CaptureKey<'a> = dyn Fn(&Key, &Key, Modifiers, bool) -> bool + 'a;

struct Gate<'a, M> {
    content: Element<'a, M>,
    captures: Box<CaptureKey<'a>>,
    on_key: Box<dyn Fn(KeyInput) -> M + 'a>,
    returns_to_box: bool,
    on_number: Option<Box<OnNumber<'a, M>>>,
    on_leave_box: Option<M>,
    pointer: super::pointer::Pointer,
    shrinking: Option<iced::advanced::widget::Id>,
}

/// Where the scrollable of this id shows, in the window.
struct AreaOf<'a> {
    id: &'a iced::advanced::widget::Id,
    shown: Shown,
    area: Option<Rectangle>,
}
impl Operation for AreaOf<'_> {
    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id == Some(self.id) {
            self.area = self.shown.visible(bounds);
        }
        self.shown.scrollable(bounds, translation);
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        if self.area.is_some() {
            return;
        }
        let scrolled = self.shown.enter();
        operate(self);
        self.shown.leave(scrolled);
    }
}

#[derive(Default)]
struct FieldFocus(bool);
impl Operation for FieldFocus {
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn Focusable,
    ) {
        self.0 |= state.is_focused();
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Takes the keys from every field for the window, which was asked to have them: the next is its own, however soon.
pub(crate) struct HandOver;
impl<T> Operation<T> for HandOver {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(state) = state.downcast_mut::<State>() {
            state.typed = None;
        }
    }
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn Focusable,
    ) {
        state.unfocus();
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
}

/// The key that is down now gives the keys to a field, and is to do nothing there however long it is held.
pub(crate) struct HandBack;
impl<T> Operation<T> for HandBack {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(state) = state.downcast_mut::<State>() {
            state.spent = true;
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }
}

/// Finds who has the keyboard: any field, and whether it is a page of text.
#[derive(Default)]
struct Typing {
    field: bool,
    page: bool,
    /// The focusable that comes next is a page of text.
    next: bool,
}
impl Operation for Typing {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        self.next |= state.is::<super::tall_text::KeepsKeys>();
    }
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn Focusable,
    ) {
        let page = std::mem::take(&mut self.next);
        self.field |= state.is_focused();
        self.page |= page && state.is_focused();
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Tells the controls that take Return or Down whose the next one is.
struct TellKey {
    typed: bool,
}
impl Operation for TellKey {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(told) = state.downcast_mut::<KeyIsTyped>() {
            told.0 = self.typed;
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Finds the selected number box, and gives it the keyboard or takes it away.
#[derive(Default)]
struct SelectedBox {
    set: Option<Set>,
    /// The number box whose input comes next: whether it is the selected one, and has parts.
    next: Option<(bool, bool)>,
    /// Some number box has the keyboard.
    any_focused: bool,
    /// The window shows the selected box.
    found: bool,
    /// The box was given the keyboard.
    given: bool,
}
#[derive(Clone, Copy)]
enum Set {
    /// Gives the box the keyboard for this key, if it is one of the box's.
    Give(BoxKey),
    Take,
}
impl SelectedBox {
    fn set(set: Set) -> Self {
        Self {
            set: Some(set),
            ..Self::default()
        }
    }
}
impl Operation for SelectedBox {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if let Some(number) = state.downcast_ref::<super::NumberBox>() {
            self.next = Some((number.selected, number.parts));
        }
    }
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn Focusable,
    ) {
        let Some((selected, parts)) = self.next.take() else {
            return;
        };
        self.any_focused |= state.is_focused();
        if !selected || self.found {
            return;
        }
        self.found = true;
        match self.set {
            Some(Set::Give(key)) if key != BoxKey::Parts || parts => {
                state.focus();
                self.given = true;
            }
            Some(Set::Take) => state.unfocus(),
            _ => {}
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Takes the keyboard from a field that a press at `at` fell outside of.
struct LeaveField {
    at: Point,
    shown: Shown,
    /// A number box lets go at any press outside it. A text field does at the presses it would
    /// itself, if it heard of them: the left button's and a finger's.
    texts: bool,
    /// The number box whose input comes next, where it shows.
    number: Option<Option<Rectangle>>,
}
impl Operation for LeaveField {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if state.is::<super::NumberBox>() {
            self.number = Some(self.shown.visible(bounds));
        }
    }
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn Focusable,
    ) {
        let number = self.number.take();
        if !state.is_focused() || (number.is_none() && !self.texts) {
            return;
        }
        let visible = number.unwrap_or_else(|| self.shown.visible(bounds));
        if !visible.is_some_and(|visible| visible.contains(self.at)) {
            state.unfocus();
        }
    }
    fn scrollable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        self.shown.scrollable(bounds, translation);
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let scrolled = self.shown.enter();
        operate(self);
        self.shown.leave(scrolled);
    }
}

/// What a selected number box does with a key pressed while no field has the keyboard.
#[derive(Clone, Copy, PartialEq)]
enum BoxKey {
    /// Starts a number: the box keeps the keyboard.
    Opens,
    /// Steps the value: the box has the keyboard for this key only.
    Steps,
    /// Chooses a part of a musical time, likewise.
    Parts,
}

fn box_key(event: &Event) -> Option<BoxKey> {
    use iced::keyboard::key::Named;
    let Event::Keyboard(KeyEvent::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    if super::adjustment::opens_a_number(key, *modifiers).is_some() {
        Some(BoxKey::Opens)
    } else if super::adjustment::arrow(key, *modifiers).is_some() {
        Some(BoxKey::Steps)
    } else {
        (modifiers.is_empty() && matches!(key, Key::Named(Named::ArrowLeft | Named::ArrowRight)))
            .then_some(BoxKey::Parts)
    }
}

impl<M> Gate<'_, M> {
    fn typing(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer) -> Typing {
        let mut typing = Typing::default();
        let tree = &mut tree.children[0];
        let content = self.content.as_widget_mut();
        content.operate(tree, layout, renderer, &mut typing);
        typing
    }
}

impl<M> Widget<M, iced::Theme, Renderer> for Gate<'_, M> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }
    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }
    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        operation.custom(None, layout.bounds(), tree.state.downcast_mut::<State>());
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        self.pointer.report(event, cursor);
        use iced::advanced::input_method::Event::{Commit, Preedit};
        let pressed = matches!(event, Event::Keyboard(KeyEvent::KeyPressed { .. }));
        // An input method also opens and closes, as it does when the text goes: that is no typing.
        let types = pressed || matches!(event, Event::InputMethod(Preedit(..) | Commit(_)));
        let mut typing = Typing::default();
        if types {
            typing = self.typing(tree, layout, renderer);
        }
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Keyboard(KeyEvent::KeyPressed { repeat: true, .. }) if state.spent => {
                shell.capture_event();
                return;
            }
            Event::Keyboard(KeyEvent::KeyPressed { .. } | KeyEvent::KeyReleased { .. }) => {
                state.spent = false;
            }
            _ => {}
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(iced::touch::Event::FingerPressed { .. }) => state.typed = None,
            Event::Keyboard(pressed @ KeyEvent::KeyPressed { key, .. }) if !typing.field => {
                let now = crate::gesture_clock::now();
                let goes_on = (state.typed.take())
                    .is_some_and(|typed| now.saturating_duration_since(typed) < PAUSE);
                if goes_on && super::tall_text::takes(pressed) {
                    // Escape gives the keyboard back, as it would have from the text.
                    let escape = *key == Key::Named(iced::keyboard::key::Named::Escape);
                    state.typed = (!escape).then_some(now);
                    super::picker::keep_key(key);
                    shell.capture_event();
                    return;
                }
            }
            _ => {}
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event
            && let Some(id) = &self.shrinking
        {
            let mut find = AreaOf {
                id,
                shown: Shown::default(),
                area: None,
            };
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut find,
            );
            if self.pointer.fell_through(find.area) {
                shell.capture_event();
                return;
            }
        }
        let input = match event {
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modified_key,
                modifiers,
                repeat,
                ..
            }) => Some(KeyInput {
                key: key.clone(),
                modified_key: modified_key.clone(),
                modifiers: *modifiers,
                pressed: true,
                repeat: *repeat,
            }),
            Event::Keyboard(iced::keyboard::Event::KeyReleased {
                key,
                modified_key,
                modifiers,
                ..
            }) => Some(KeyInput {
                key: key.clone(),
                modified_key: modified_key.clone(),
                modifiers: *modifiers,
                pressed: false,
                repeat: false,
            }),
            _ => None,
        };
        if let Some(input) = input
            && (self.captures)(
                &input.key,
                &input.modified_key,
                input.modifiers,
                input.pressed,
            )
        {
            // Query the actual widget focus before dispatch, including untouched fields.
            // All current iced focusables are text inputs/editors; latched button focus
            // lives in ControlFocus and deliberately does not exempt a mapped key.
            let mut focus = FieldFocus::default();
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut focus,
            );
            if !focus.0 {
                shell.publish((self.on_key)(input));
                shell.capture_event();
                return;
            }
        }
        let mut operate = |tree: &mut Tree, operation: &mut dyn Operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        };
        // The selected control's key, unless a field or a menu has the keyboard.
        let key = box_key(event).filter(|_| {
            let mut focus = FieldFocus::default();
            if self.returns_to_box && !shell.is_event_captured() {
                operate(tree, &mut focus);
            } else {
                return false;
            }
            !focus.0
        });
        use iced::keyboard::key::Named::{ArrowDown, Enter};
        let is_told = matches!(
            event,
            Event::Keyboard(KeyEvent::KeyPressed {
                key: Key::Named(Enter | ArrowDown),
                ..
            })
        );
        if is_told {
            let mut focus = FieldFocus::default();
            operate(tree, &mut focus);
            operate(tree, &mut TellKey { typed: focus.0 });
        }
        let mut look = SelectedBox::default();
        if let Some(key) = key {
            look = SelectedBox::set(Set::Give(key));
            operate(tree, &mut look);
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
        if types {
            // What the text let by is no typing, and Escape gave the keyboard back.
            let took = typing.page
                && shell.is_event_captured()
                && self.typing(tree, layout, renderer).page;
            if took || pressed {
                let state = tree.state.downcast_mut::<State>();
                state.typed = took.then(crate::gesture_clock::now);
            }
        }
        let mut operate = |tree: &mut Tree, operation: &mut dyn Operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        };
        if let Some(key) = key {
            if look.given && key != BoxKey::Opens {
                operate(tree, &mut SelectedBox::set(Set::Take));
            }
            if !look.found
                && !shell.is_event_captured()
                && let Some(on_number) = &self.on_number
                && let Event::Keyboard(KeyEvent::KeyPressed { key, modifiers, .. }) = event
                && let Some(text) = super::adjustment::opens_a_number(key, *modifiers)
            {
                shell.publish(on_number(text));
                shell.capture_event();
            }
            return;
        }
        let (at, texts) = match event {
            Event::Mouse(mouse::Event::ButtonPressed(button)) => {
                (cursor.position(), *button == mouse::Button::Left)
            }
            Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
                (Some(*position), true)
            }
            Event::Keyboard(KeyEvent::KeyPressed {
                key: Key::Named(iced::keyboard::key::Named::Escape),
                ..
            }) if self.returns_to_box => {
                // The window restores the value; the box only lets go, as Return makes it.
                operate(tree, &mut SelectedBox::set(Set::Take));
                return;
            }
            _ => return,
        };
        // A menu's own presses are not presses away from the box it was opened on.
        if self.returns_to_box
            && let Some(at) = at
        {
            let mut leave = LeaveField {
                at,
                shown: Shown::default(),
                texts,
                number: None,
            };
            operate(tree, &mut leave);
        }
        let mut look = SelectedBox::default();
        operate(tree, &mut look);
        if look.found
            && !look.any_focused
            && let Some(left) = self.on_leave_box.take()
        {
            shell.publish(left);
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(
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
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, iced::Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

#[cfg(test)]
mod tests;
