//! Tab while a pane or popup is open: round its own controls, in the order they are drawn, and never out of
//! it. What lies over the window holds the keyboard (`menu_keys`), so no field behind it can be reached.
use crate::drafts::ControlId;
use crate::messages::Message;
use iced::advanced::widget::{
    Id, Operation,
    operation::{Outcome, Scrollable},
};
use iced::{Rectangle, Task, Vector};

/// The container of whatever is open over the window.
pub(super) const LAYER: &str = "open-layer";

/// Select the next (or previous) enabled control of the open layer after `left`, the selected one. From none
/// of them it is the first (or last).
pub(crate) fn tab(left: Option<ControlId>, backwards: bool) -> Task<Message> {
    iced::advanced::widget::operate(Round {
        left,
        backwards,
        inside: false,
        controls: vec![],
        entering: None,
        list: None,
    })
}

/// A scrolled list, and where its content starts.
#[derive(Clone)]
struct List {
    id: Id,
    top: f32,
}

struct Round {
    left: Option<ControlId>,
    backwards: bool,
    /// Past the window, in what lies over it, which is drawn last.
    inside: bool,
    controls: Vec<Reach>,
    /// The list whose content the next `traverse` goes into.
    entering: Option<List>,
    list: Option<List>,
}

impl Operation<Message> for Round {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        let outer = self.list.clone();
        self.list = self.entering.take().or(outer.clone());
        operate(self);
        self.list = outer;
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        self.inside |= id == Some(&Id::new(LAYER));
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        _: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.entering = id.map(|id| List {
            id: id.clone(),
            top: bounds.y,
        });
    }

    fn custom(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn std::any::Any) {
        if self.inside
            && let Some((control, true)) = crate::control_focus::marked(state)
        {
            self.controls.push(Reach {
                control,
                bounds,
                list: self.list.clone(),
            });
        }
    }

    fn finish(&self) -> Outcome<Message> {
        let count = self.controls.len();
        let at = |control| self.controls.iter().position(|c| c.control == control);
        let next = match (self.left.and_then(at), self.backwards) {
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
            (None, false) => 0,
            (None, true) => count.saturating_sub(1),
        };
        match self.controls.get(next) {
            Some(reached) => Outcome::Chain(Box::new(reached.clone())),
            None => Outcome::None,
        }
    }
}

/// Selects one control, after its list has scrolled just enough to show it.
#[derive(Clone)]
struct Reach {
    control: ControlId,
    bounds: Rectangle,
    list: Option<List>,
}

impl Operation<Message> for Reach {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Message>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if let Some(list) = &self.list
            && id == Some(&list.id)
            && let Some(y) = crate::control::viewport::reveal(
                self.bounds.y - list.top,
                self.bounds.height,
                translation.y,
                bounds.height,
            )
        {
            state.scroll_to(iced::widget::scrollable::AbsoluteOffset {
                x: None,
                y: Some(y),
            });
        }
    }

    fn finish(&self) -> Outcome<Message> {
        Outcome::Some(Message::ControlFocused(self.control))
    }
}
