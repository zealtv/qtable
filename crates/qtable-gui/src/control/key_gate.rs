//! Window keyboard gate: mapped keys run before widgets, except in a focused field.
//! Uses the rendered widget tree, so clicking into an untouched number or rename field
//! protects it just as typing a draft does. Policy and engine commands stay with the client.
//! It also gives a selected number box the keyboard back: Return and Escape let go of it, so that
//! Space, shortcuts and mapped keys work, and the next digit or arrow is still the box's, as at a
//! selected dial (decided 2026-12-23, after Live). A press that leaves the box takes its keys and,
//! where it selects nothing else, its selection, so a box that looks selected takes the keys.
//! The box itself may never hear of that press: a `Stack` hands on nothing once something has taken
//! the event, so a press the grid takes stops there. The gate therefore takes the keys away itself,
//! and the window's focus check, made at the release, sets what was typed.
//! As the root widget, it also reports the window pointer before any scrollable translates it.
use super::map_layer::Shown;
use iced::advanced::widget::{Operation, Tree, operation::Focusable, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use iced::keyboard::{Key, Modifiers};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Vector, mouse};

pub(crate) fn key_gate<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    captures: impl Fn(&Key, &Key, Modifiers, bool) -> bool + 'a,
    on_key: impl Fn(KeyInput) -> M + 'a,
    // Whether the selected number box may take keys: false while a menu holds the keyboard.
    returns_to_box: bool,
    // Published once a press has left the selected number box, after what the press itself did.
    on_leave_box: Option<M>,
    pointer: super::pointer::Pointer,
) -> Element<'a, M> {
    Element::new(Gate {
        returns_to_box,
        on_leave_box,
        content: content.into(),
        captures: Box::new(captures),
        on_key: Box::new(on_key),
        pointer,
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

type CaptureKey<'a> = dyn Fn(&Key, &Key, Modifiers, bool) -> bool + 'a;

struct Gate<'a, M> {
    content: Element<'a, M>,
    captures: Box<CaptureKey<'a>>,
    on_key: Box<dyn Fn(KeyInput) -> M + 'a>,
    returns_to_box: bool,
    on_leave_box: Option<M>,
    pointer: super::pointer::Pointer,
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

#[derive(Default)]
struct State {
    /// The last press was on a number box. The window's selection alone doesn't say: it may have
    /// come to a box by another way, and the arrows are then the timeline's.
    pressed_box: bool,
}

/// Finds the selected number box, and gives it the keyboard or takes it away.
#[derive(Default)]
struct SelectedBox {
    set: Option<bool>,
    /// The number box whose input comes next: whether it is the selected one, and has parts.
    next: Option<(bool, bool)>,
    /// Some number box has the keyboard.
    any_focused: bool,
    /// The selected box, if the window shows it: whether it has the keyboard, and has parts.
    found: Option<(bool, bool)>,
}
impl SelectedBox {
    fn focus(set: bool) -> Self {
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
        if !selected || self.found.is_some() {
            return;
        }
        self.found = Some((state.is_focused(), parts));
        match self.set {
            Some(true) => state.focus(),
            Some(false) => state.unfocus(),
            None => {}
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

/// Takes the keyboard from a number box that a press at `at` fell outside of.
struct LeaveBox {
    at: Point,
    shown: Shown,
    /// The press missed the number box whose input comes next.
    missed: bool,
}
impl Operation for LeaveBox {
    fn custom(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        bounds: Rectangle,
        state: &mut dyn std::any::Any,
    ) {
        if state.is::<super::NumberBox>() {
            let visible = self.shown.visible(bounds);
            self.missed = !visible.is_some_and(|visible| visible.contains(self.at));
        }
    }
    fn focusable(
        &mut self,
        _: Option<&iced::advanced::widget::Id>,
        _: Rectangle,
        state: &mut dyn Focusable,
    ) {
        if std::mem::take(&mut self.missed) && state.is_focused() {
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
    use iced::keyboard::{Event as KeyEvent, key::Named};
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
        self.pointer.report(cursor);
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
        let taken = shell.is_event_captured();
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
        let mut operate = |tree: &mut Tree, operation: &mut dyn Operation| {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                operation,
            );
        };
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_))
            | Event::Touch(iced::touch::Event::FingerPressed { .. }) => {
                let at = match event {
                    Event::Touch(iced::touch::Event::FingerPressed { position, .. }) => {
                        Some(*position)
                    }
                    _ => cursor.position(),
                };
                // A menu's own presses are not presses away from the box it was opened on.
                if self.returns_to_box
                    && let Some(at) = at
                {
                    let mut leave = LeaveBox {
                        at,
                        shown: Shown::default(),
                        missed: false,
                    };
                    operate(tree, &mut leave);
                }
                let mut look = SelectedBox::default();
                operate(tree, &mut look);
                tree.state.downcast_mut::<State>().pressed_box = look.any_focused;
                if look.found.is_some()
                    && !look.any_focused
                    && let Some(left) = self.on_leave_box.take()
                {
                    shell.publish(left);
                }
                return;
            }
            Event::Keyboard(iced::keyboard::Event::KeyPressed { .. }) => {}
            _ => return,
        }
        if !self.returns_to_box || !tree.state.downcast_ref::<State>().pressed_box {
            return;
        }
        if matches!(
            event,
            Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: Key::Named(iced::keyboard::key::Named::Escape),
                ..
            })
        ) {
            // The window restores the value; the box only lets go, as Return makes it.
            operate(tree, &mut SelectedBox::focus(false));
            return;
        }
        let Some(key) = box_key(event).filter(|_| !taken && !shell.is_event_captured()) else {
            return;
        };
        let mut focus = FieldFocus::default();
        operate(tree, &mut focus);
        let mut look = SelectedBox::default();
        operate(tree, &mut look);
        let Some((_, parts)) = look.found else {
            return;
        };
        if focus.0 || (key == BoxKey::Parts && !parts) {
            return;
        }
        operate(tree, &mut SelectedBox::focus(true));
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
        if key != BoxKey::Opens {
            self.content.as_widget_mut().operate(
                &mut tree.children[0],
                layout,
                renderer,
                &mut SelectedBox::focus(false),
            );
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
