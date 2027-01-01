//! The hand on a control of several arguments: an XY pad, a part of a colour, a span. A press takes the value
//! where it is or puts it under the pointer, and a drag goes on from there, fine with Shift. A held arrow key
//! steps an axis and is one gesture. Letting go ends either, and so do the window losing the keyboard and Map
//! Mode coming on. The last hand on a value has it: a drag's first change takes it from a held key. A new
//! gesture for all of them goes in here; what a place means is the control's to say (`Joint`).
use super::adjustment::{Adjustment, FINE_FACTOR, Keyboard, axis_arrow};
use crate::control_focus::{ControlId, ControlKey};
use crate::style::detail::NUMBER_DRAG_DEAD_ZONE;
use iced::keyboard::{self, Key as KeyName, Modifiers, key::Named};
use iced::widget::canvas;
use iced::{Point, Rectangle, Size, mouse};

/// A place, or a part of one: across then up, each a fraction of its range.
pub(crate) type Place = [f64; 2];
/// What a hand sets. An axis it leaves alone is None.
pub(crate) type Set = [Option<f64>; 2];

/// Fractions are reported in steps of this part of the range, as a slider's are.
const STEPS: f64 = 1000.0;

/// The control as the hand finds it.
pub(super) struct Standing<Key: ControlKey> {
    pub id: ControlId<Key>,
    /// Whether a hand may take it: not where it is disabled, nor in Map Mode.
    pub live: bool,
    pub focused: bool,
    pub shift: bool,
}

/// What a press does.
pub(super) struct Press<Grip> {
    /// What it takes hold of.
    pub grip: Grip,
    /// Where it puts the value at once. None where it takes the value as it is.
    pub jump: Option<Place>,
    /// Whether a handle past an edge waits there for the pointer to come back to it. Else it turns round with
    /// the pointer, as a slider's bar does.
    pub waits: bool,
}

/// How much of what the held keys move a drag sets too.
pub(super) enum Shared {
    Nothing,
    Part,
    All,
}

/// A control that the hand plays, and what a place means for it.
pub(super) trait Joint<M> {
    type Key: ControlKey;
    /// What a press takes hold of, which the arrow keys move from then on.
    type Grip: Copy + Default + PartialEq;

    fn standing(&self) -> Standing<Self::Key>;
    /// The room in which the pointer goes from one end of each range to the other.
    fn room(&self, bounds: Rectangle) -> Size;
    fn press(&self, bounds: Rectangle, position: Point) -> Press<Self::Grip>;
    /// Where the value that `grip` moves stands.
    fn at(&self, grip: Self::Grip) -> Place;
    /// How far down and up each axis goes.
    fn limits(&self, _: Self::Grip) -> [[f64; 2]; 2] {
        [[0.0, 1.0]; 2]
    }
    /// The arrow key `key`: the axis it steps, whether up, and its name.
    fn arrow(&self, key: &KeyName, modifiers: Modifiers) -> Option<(usize, bool, Named)> {
        axis_arrow(key, modifiers)
    }
    /// The step of an arrow key from `now`.
    fn step(&self, grip: Self::Grip, axis: usize, now: f64, up: bool, fine: bool) -> f64;
    /// What an arrow key on one axis says of the other, which its own key has `held` at a value and which was
    /// at `began` as the first key went down.
    fn beside(&self, held: Option<f64>, began: f64) -> Option<f64>;
    /// How much of what `keys` moves a drag of `drag` sets.
    fn shared(&self, _drag: Self::Grip, _keys: Self::Grip) -> Shared {
        Shared::All
    }
    /// The value set, and the end of the gesture when `done`.
    fn set(&self, grip: Self::Grip, set: Set, done: bool) -> M;
    /// The second press of a double click. None where that is one more press.
    fn home(&self) -> Option<M>;
    /// A press that has set nothing yet.
    fn taken(&self, _: Self::Grip) -> Option<M> {
        None
    }
    /// The figure at `position`, which a click asks for.
    fn figure_at(&self, _bounds: Rectangle, _position: Point) -> Option<usize> {
        None
    }
    fn on_figure(&self, _: usize) -> Option<M> {
        None
    }
}

/// `set` over `now`, for a control that says its whole value.
pub(super) fn over(set: Set, now: Place) -> Place {
    std::array::from_fn(|axis| set[axis].unwrap_or(now[axis]))
}

pub(super) struct Hand<Key, Grip> {
    id: Option<ControlId<Key>>,
    /// What the last press took.
    grip: Grip,
    dragging: Option<Movement>,
    click: super::double_click::Presses,
    modifiers: Modifiers,
    /// The arrow key held on each axis, and what they move and where that stood as the first went down. A press
    /// may take something else meanwhile.
    keys: [Keyboard; 2],
    key_grip: Grip,
    /// Whether it still has a drag to end, for one event says one thing.
    leaving: bool,
    began: Place,
}

impl<Key, Grip: Default> Default for Hand<Key, Grip> {
    fn default() -> Self {
        Self {
            id: None,
            grip: Grip::default(),
            dragging: None,
            click: Default::default(),
            modifiers: Modifiers::NONE,
            keys: Default::default(),
            key_grip: Grip::default(),
            leaving: false,
            began: Place::default(),
        }
    }
}

struct Movement {
    pointer: Point,
    /// The room at the press: a face laid out anew under the drag doesn't move the value.
    room: Size,
    waits: bool,
    /// Where the steps are counted from.
    initial: Place,
    exact: Place,
    at: Place,
    /// Whether it has said a change.
    said: bool,
    /// The figure under the press, until that is a drag.
    figure: Option<usize>,
}

impl Movement {
    /// Follows the pointer to `to` between `limits`, and says whether the value moved.
    fn move_to(&mut self, to: Point, limits: [[f64; 2]; 2], fine: bool) -> bool {
        if self.room.width <= 0.0 || self.room.height <= 0.0 {
            return false;
        }
        let pace = if fine { FINE_FACTOR } else { 1.0 };
        let by = [
            f64::from((to.x - self.pointer.x) / self.room.width) * pace,
            f64::from((self.pointer.y - to.y) / self.room.height) * pace,
        ];
        self.pointer = to;
        for (axis, [least, most]) in limits.into_iter().enumerate() {
            self.exact[axis] += by[axis];
            if !self.waits {
                self.exact[axis] = self.exact[axis].max(least).min(most);
            }
        }
        let at = self.stepped(limits);
        let moved = at != self.at;
        self.at = at;
        moved
    }

    /// Whether it has moved the value and not said so yet.
    fn owes(&self) -> bool {
        !self.said && self.at != self.initial
    }

    /// Whether it has set the value.
    fn changed(&self) -> bool {
        self.said || self.owes()
    }

    fn stepped(&self, limits: [[f64; 2]; 2]) -> Place {
        std::array::from_fn(|axis| {
            let (from, exact, [least, most]) = (self.initial[axis], self.exact[axis], limits[axis]);
            let at = if exact <= least || exact >= most {
                exact
            } else {
                from + ((exact - from) * STEPS).round() / STEPS
            };
            at.max(least).min(most)
        })
    }
}

impl<Key: ControlKey, Grip: Copy + Default + PartialEq> Hand<Key, Grip> {
    /// What it has of the control now, by the pointer or else by a key.
    pub fn held(&self) -> Option<Grip> {
        let by_key = self.keyed().then_some(self.key_grip);
        self.dragging.as_ref().map(|_| self.grip).or(by_key)
    }

    fn keyed(&self) -> bool {
        self.keys.iter().any(|key| key.at().is_some())
    }

    /// What the held keys have set, or the one on `axis`.
    fn by_keys<M>(&self, control: &impl Joint<M>, axis: Option<usize>) -> Set {
        std::array::from_fn(|at| {
            let held = self.keys[at].at();
            let own = held.filter(|_| axis.is_none_or(|axis| axis == at));
            own.or_else(|| control.beside(held, self.began[at]))
        })
    }

    /// Lets go of the keys, and says so.
    fn drop_keys<M>(&mut self, control: &impl Joint<M, Grip = Grip>) -> Option<canvas::Action<M>> {
        let held = self.keyed().then(|| self.by_keys(control, None));
        self.keys = Default::default();
        Some(canvas::Action::publish(control.set(
            self.key_grip,
            held?,
            true,
        )))
    }

    /// Ends what the hand was doing where it stands, as letting go does. Called again while it is `leaving`.
    fn cut_short<M>(&mut self, control: &impl Joint<M, Grip = Grip>) -> Option<canvas::Action<M>> {
        let drag = self.dragging.take().filter(Movement::changed);
        let Some(drag) = drag else {
            self.leaving = false;
            return self.drop_keys(control);
        };
        // Keys that are still held have something else than the drag, and are let go of first, as they had it
        // before.
        self.leaving = self.keyed();
        if self.leaving {
            self.dragging = Some(drag);
            return self.drop_keys(control);
        }
        let left = control.set(self.grip, drag.at.map(Some), true);
        Some(canvas::Action::publish(left))
    }

    fn keys_give_way(&mut self) {
        self.keys.iter_mut().for_each(Keyboard::give_way);
    }

    /// The change that the drag has made, which it takes from the held keys. Where they had more than it sets,
    /// their own end is said first, so that a control which sends on a release sends the rest too, and the drag
    /// owes its change to the next event.
    fn drag_says<M>(&mut self, control: &impl Joint<M, Grip = Grip>) -> Option<canvas::Action<M>> {
        if self.keyed() {
            match control.shared(self.grip, self.key_grip) {
                Shared::Nothing => {}
                Shared::Part => return self.drop_keys(control),
                Shared::All => self.keys_give_way(),
            }
        }
        let drag = self.dragging.as_mut()?;
        drag.said = true;
        let set = control.set(self.grip, drag.at.map(Some), false);
        Some(canvas::Action::publish(set))
    }

    /// The arrow keys on a selected control: each held key is one gesture.
    fn arrows<M>(
        &mut self,
        control: &impl Joint<M, Grip = Grip>,
        focused: bool,
        event: &canvas::Event,
    ) -> Option<canvas::Action<M>> {
        if !focused {
            return self.drop_keys(control);
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) => {
                let (axis, up, name) = control.arrow(key, *modifiers)?;
                if !self.keyed() {
                    self.key_grip = self.grip;
                    self.began = control.at(self.grip);
                }
                let grip = self.key_grip;
                let (from, dragging) = (control.at(grip)[axis], self.dragging.is_some());
                let step = |now| control.step(grip, axis, now, up, modifiers.shift());
                let stepped = self.keys[axis].press(name, *repeat, dragging, from, step);
                Some(match stepped {
                    Adjustment::Change(_) => {
                        let set = self.by_keys(control, Some(axis));
                        canvas::Action::publish(control.set(grip, set, false)).and_capture()
                    }
                    _ => canvas::Action::capture(),
                })
            }
            canvas::Event::Keyboard(keyboard::Event::KeyReleased {
                key: KeyName::Named(key),
                ..
            }) => {
                let axis = self.keys.iter().position(|held| held.is(*key))?;
                let set = self.by_keys(control, Some(axis));
                self.keys[axis] = Keyboard::default();
                let left = control.set(self.key_grip, set, true);
                Some(canvas::Action::publish(left).and_capture())
            }
            _ => None,
        }
    }

    /// Takes hold as `press` says, and says what that has set.
    fn take<M>(
        &mut self,
        control: &impl Joint<M, Grip = Grip>,
        (bounds, position): (Rectangle, Point),
        press: Press<Grip>,
        figure: Option<usize>,
    ) -> canvas::Action<M> {
        self.grip = press.grip;
        let from = control.at(self.grip);
        let jump = press.jump.filter(|_| figure.is_none());
        let mut drag = Movement {
            pointer: position,
            room: control.room(bounds),
            waits: press.waits,
            // Steps counted from the range's own ends, so the same place gives the same number.
            initial: if jump.is_some() { [0.0; 2] } else { from },
            exact: jump.unwrap_or(from),
            at: from,
            said: false,
            figure,
        };
        let said = if jump.is_some() {
            // The press is the change, wherever the handle stood.
            drag.at = drag.stepped(control.limits(self.grip));
            self.dragging = Some(drag);
            self.drag_says(control)
        } else {
            self.dragging = Some(drag);
            control.taken(self.grip).map(canvas::Action::publish)
        };
        said.unwrap_or_else(canvas::Action::capture).and_capture()
    }

    pub fn update<M>(
        &mut self,
        control: &impl Joint<M, Key = Key, Grip = Grip>,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let standing = control.standing();
        if self.id != Some(standing.id) {
            *self = Self::default();
            self.id = Some(standing.id);
        }
        let blurred = matches!(event, canvas::Event::Window(iced::window::Event::Unfocused));
        if blurred {
            self.modifiers = Modifiers::NONE;
        }
        if blurred || self.leaving || !standing.live {
            return self.cut_short(control);
        }
        if let Some(action) = self.arrows(control, standing.focused, event) {
            return Some(action);
        }
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                self.modifiers = *modifiers;
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                if cursor.is_over(bounds) =>
            {
                let position = cursor.position()?;
                if let Some(home) = control.home()
                    && self.click.register(position)
                {
                    self.dragging = None;
                    self.keys_give_way();
                    return Some(canvas::Action::publish(home).and_capture());
                }
                self.modifiers = if standing.shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                };
                let press = control.press(bounds, position);
                let figure = control.figure_at(bounds, position);
                Some(self.take(control, (bounds, position), press, figure))
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let drag = self.dragging.as_mut()?;
                // The coordinates of the press, also outside the control and inside a scrolled chain.
                let position = cursor.land().position()?;
                if drag.figure.is_some() {
                    // Nearer than this it is still a click on the figure.
                    if drag.pointer.distance(position) < NUMBER_DRAG_DEAD_ZONE {
                        return Some(canvas::Action::capture());
                    }
                    drag.figure = None;
                    let press = control.press(bounds, position);
                    if press.jump.is_some() {
                        return Some(self.take(control, (bounds, position), press, None));
                    }
                }
                if !drag.move_to(position, control.limits(self.grip), self.modifiers.shift()) {
                    return Some(canvas::Action::capture());
                }
                Some(self.drag_says(control)?.and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let drag = self.dragging.take()?;
                let said = if drag.changed() {
                    Some(control.set(self.grip, drag.at.map(Some), true))
                } else {
                    drag.figure.and_then(|figure| control.on_figure(figure))
                };
                let action =
                    said.map_or_else(canvas::Action::request_redraw, canvas::Action::publish);
                Some(action.and_capture())
            }
            _ if self.dragging.as_ref().is_some_and(Movement::owes) => self.drag_says(control),
            _ => None,
        }
    }
}
