//! The pointer on a points display: a drag of the cross or of the ring's node, a double click on
//! either, and which point the pointer is on.
use super::{Placed, Scene, placed, point_at, scale};
use crate::control::{adjustment, double_click};
use iced::widget::canvas;
use iced::{Point, Rectangle, Size, keyboard, mouse};

/// How far from a handle's middle a press still takes it, on either axis.
const REACH: f32 = 6.0;
/// A drag moves by this part of the room, as a slider moves by this part of its range.
const STEPS: f64 = 1000.0;

/// The two marks of a guide that a drag takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Handle {
    Centre,
    Ring,
}

/// Where a drag has taken a guide, in the room's units and not held to any range. An axis the drag
/// hasn't moved is None.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Moved {
    Centre { x: Option<f64>, y: Option<f64> },
    Ring { radius: f64 },
}

/// What a hand does to a handle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Drag {
    /// It took it, and has moved nothing yet.
    Taken,
    /// A step of a drag.
    To(Moved),
    /// The drag ended here, by a release or the window losing the focus.
    Ended(Moved),
    /// A double click: back to the default.
    Reset(Handle),
}

/// What a display with handles reports.
pub(crate) struct Handles<'a, M> {
    /// Whether a press takes a handle: not in Map Mode.
    pub live: bool,
    /// Whether the display says which point the pointer is on: not while a button is down.
    pub points: bool,
    /// What the guide stands for. A drag ends when it changes, so it never moves on in the values
    /// of another.
    pub about: usize,
    pub on_drag: Box<dyn Fn(Drag) -> M + 'a>,
    /// The pointer came onto a point (by its place among the dots), or left it.
    pub on_point: Box<dyn Fn(Option<usize>) -> M + 'a>,
}

/// The handle at `at` on a display of `size`.
pub(super) fn handle_at(scene: &Scene, size: Size, at: Point) -> Option<Handle> {
    let Placed { centre, node, .. } = placed(&scene.room, scene.guide.as_ref()?, size)?;
    let near = |to: Point| (to.x - at.x).abs() <= REACH && (to.y - at.y).abs() <= REACH;
    [(Handle::Centre, centre), (Handle::Ring, node)]
        .into_iter()
        .filter(|(_, to)| near(*to))
        .min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)))
        .map(|(handle, _)| handle)
}

/// A value under a drag: where the hand has it, and what was last reported.
#[derive(Clone, Copy, Debug)]
struct Value {
    initial: f64,
    exact: f64,
    /// None until the drag has moved it.
    reported: Option<f64>,
}

impl Value {
    fn new(initial: f64) -> Self {
        Self {
            initial,
            exact: initial,
            reported: None,
        }
    }

    /// Moves by `delta`, reported in steps of `step`. Answers whether what is reported changed.
    fn by(&mut self, delta: f64, step: f64) -> bool {
        self.exact += delta;
        let steps = ((self.exact - self.initial) / step).round();
        let now = self.initial + steps * step;
        if self.reported.unwrap_or(self.initial) == now {
            return false;
        }
        self.reported = Some(now);
        true
    }
}

#[derive(Debug)]
enum Taken {
    Centre {
        x: Value,
        y: Value,
    },
    /// With the cross's place, which the radius is measured from.
    Ring {
        radius: Value,
        centre: Point,
    },
}

#[derive(Debug)]
struct Dragging {
    about: usize,
    /// Where the pointer was last, from the display's top left.
    at: Point,
    taken: Taken,
}

impl Dragging {
    fn moved(&self) -> Option<Moved> {
        match &self.taken {
            Taken::Centre { x, y } => {
                let (x, y) = (x.reported, y.reported);
                (x.is_some() || y.is_some()).then_some(Moved::Centre { x, y })
            }
            Taken::Ring { radius, .. } => radius.reported.map(|radius| Moved::Ring { radius }),
        }
    }

    fn move_to(&mut self, at: Point, fine: bool, scene: &Scene, size: Size) -> bool {
        let room = &scene.room;
        let pace = if fine { adjustment::FINE_FACTOR } else { 1.0 };
        let units = pace / f64::from(scale(room, size));
        let was = std::mem::replace(&mut self.at, at);
        let (wide, high) = (f64::from(room.width()), f64::from(room.height()));
        match &mut self.taken {
            Taken::Centre { x, y } => {
                let across = x.by(f64::from(at.x - was.x) * units, wide / STEPS);
                let down = y.by(f64::from(at.y - was.y) * units, high / STEPS);
                across || down
            }
            Taken::Ring { radius, centre } => {
                let out = at.distance(*centre) - was.distance(*centre);
                radius.by(f64::from(out) * units, wide.max(high) / STEPS)
            }
        }
    }
}

/// What the pointer is doing on one display.
#[derive(Default)]
pub(super) struct Hand {
    dragging: Option<Dragging>,
    presses: double_click::Presses,
    modifiers: keyboard::Modifiers,
}

impl Hand {
    /// The handle being dragged.
    pub(super) fn dragged(&self) -> Option<Handle> {
        self.dragging.as_ref().map(|drag| match drag.taken {
            Taken::Centre { .. } => Handle::Centre,
            Taken::Ring { .. } => Handle::Ring,
        })
    }

    pub(super) fn update<M>(
        &mut self,
        handles: &Handles<'_, M>,
        scene: &Scene,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let live = handles.live && scene.guide.is_some();
        self.dragging
            .take_if(|drag| !live || drag.about != handles.about);
        let publish = |drag: Drag| canvas::Action::publish((handles.on_drag)(drag));
        match event {
            canvas::Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
                self.modifiers = *modifiers;
                None
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) if live => {
                let at = cursor.position_in(bounds)?;
                let handle = handle_at(scene, bounds.size(), at)?;
                if self.presses.register(at) {
                    self.dragging = None;
                    return Some(publish(Drag::Reset(handle)).and_capture());
                }
                let guide = scene.guide.as_ref()?;
                let taken = match handle {
                    Handle::Centre => Taken::Centre {
                        x: Value::new(guide.x),
                        y: Value::new(guide.y),
                    },
                    Handle::Ring => Taken::Ring {
                        radius: Value::new(guide.radius),
                        centre: placed(&scene.room, guide, bounds.size())?.centre,
                    },
                };
                self.dragging = Some(Dragging {
                    about: handles.about,
                    at,
                    taken,
                });
                Some(publish(Drag::Taken).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) if self.dragging.is_some() => {
                // As a slider's drag: in the coordinates of the press, also outside the display.
                let at = cursor.land().position()?;
                let at = Point::new(at.x - bounds.x, at.y - bounds.y);
                let fine = self.modifiers.shift();
                let drag = self.dragging.as_mut()?;
                let changed = drag.move_to(at, fine, scene, bounds.size());
                Some(match drag.moved().filter(|_| changed) {
                    Some(moved) => publish(Drag::To(moved)).and_capture(),
                    None => canvas::Action::capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
                if self.dragging.is_some() =>
            {
                let moved = self.dragging.take()?.moved();
                Some(match moved {
                    Some(moved) => publish(Drag::Ended(moved)).and_capture(),
                    None => canvas::Action::request_redraw().and_capture(),
                })
            }
            canvas::Event::Window(iced::window::Event::Unfocused) => {
                self.modifiers = keyboard::Modifiers::NONE;
                let moved = self.dragging.take()?.moved()?;
                Some(publish(Drag::Ended(moved)))
            }
            // A redraw catches a point that moved onto a pointer at rest, or off it.
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)
            | canvas::Event::Window(iced::window::Event::RedrawRequested(_))
                if handles.points && self.dragging.is_none() =>
            {
                let at = cursor.position_in(bounds);
                let free = at.filter(|&at| handle_at(scene, bounds.size(), at).is_none());
                let on = free.and_then(|at| point_at(scene, bounds.size(), at));
                (scene.pointed.as_ref().map(|(index, _)| *index) != on)
                    .then(|| canvas::Action::publish((handles.on_point)(on)))
            }
            _ => None,
        }
    }
}
