//! The control at the left of a lane of several numbers. Where its kind gives each point a place on
//! it, the lane is a path there: a drag moves the chosen point's place, or the figure several make,
//! and never a time. A click on a point chooses it, a double click on the path adds one, and a second
//! click on a point deletes nothing, since one is pressed again and again while a shape is worked
//! (decided 2026-12-28). An end of the path takes the other end's place where a drag brings it close, and
//! a second ring stands around the two while it does. In Draw Mode a press draws a path there instead, and moves nothing.
use super::*;
use crate::control::Nudge;
use crate::control::adjustment::axis_arrow;
use crate::control::double_click::Presses;
use crate::control::xy_pad::{Place, Room};
use crate::control::xy_path::{Course, Route, around};
use crate::inspector::lane_kind::LaneKind;
use crate::inspector::pad_gesture::{self, Grip, REACH, Side};
use crate::inspector::pad_stroke::{Laid, Stroke as Drawing};
use iced::keyboard::Modifiers;
use iced::widget::canvas::LineDash;
use qtable_engine::model::{LaneNumber, TICKS_PER_BEAT};

/// The box stands this far outside the points it is around, and a handle of it is this wide.
const BOX: f32 = 5.0;
const HANDLE: f32 = 5.0;
/// The dashes of the part of a stroke that runs past the clip's end.
const PAST_END: [f32; 2] = [2.0, 4.0];
/// The ring around two ends held together, outside the one that says a point is chosen.
const CLOSED: f32 = RING_RADIUS + 4.0;

/// The control at the left: what it is, and where it stands.
struct Pad {
    kind: &'static dyn LaneKind,
    bounds: Rectangle,
}

/// What the pointer is doing on the pad.
#[derive(Default)]
pub(super) struct Hand {
    drag: Option<pad_gesture::Hand>,
    /// A stroke in Draw Mode, and the points as it would leave them.
    stroke: Option<(Drawing, Option<Vec<Breakpoint>>)>,
    /// The point a press landed on, where several were chosen: a click leaves it chosen alone.
    alone: Option<usize>,
    /// The arrows held, one an axis, and the list they have come to.
    keys: [Option<Named>; 2],
    stepped: Option<Vec<Breakpoint>>,
    presses: Presses,
}

impl Hand {
    pub(super) fn preview(&self) -> Option<&[Breakpoint]> {
        if let Some((_, points)) = &self.stroke {
            return points.as_deref();
        }
        let drag = self.drag.as_ref().and_then(|drag| drag.preview());
        drag.or(self.stepped.as_deref())
    }

    /// Whether a drag holds the two ends of a path together.
    pub(super) fn closed(&self) -> bool {
        self.drag.as_ref().is_some_and(pad_gesture::Hand::closed)
    }

    #[cfg(test)]
    pub(super) fn stroke(&self) -> Option<&(Drawing, Option<Vec<Breakpoint>>)> {
        self.stroke.as_ref()
    }

    pub(super) fn drawing(&self) -> bool {
        self.stroke.is_some()
    }

    /// Whether the pointer is pressed on the pad.
    pub(super) fn down(&self) -> bool {
        self.drag.is_some() || self.stroke.is_some()
    }
}

/// What lies under a pointer on the pad.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Handle(Side),
    Point(usize),
    /// Within the box around several chosen points, or anywhere while one is chosen.
    Chosen,
    Nothing,
}

impl OneLane {
    fn pad(&self, size: Size) -> Option<Pad> {
        Some(Pad {
            kind: self.chosen.row.lane.kind.map(lane_kind::of)?,
            bounds: self.layout(size).picture?,
        })
    }

    /// The pad's room, where the lane's points stand on it and `at` is over it. A handle at the pad's
    /// edge is drawn half off it, and that half is the pad's too.
    fn room_at(&self, size: Size, at: Point) -> Option<Room> {
        let pad = self.pad(size)?;
        let room = pad.kind.room(pad.bounds)?;
        let handle = || {
            !self.context.draw
                && pad.bounds.expand(HANDLE / 2.0).contains(at)
                && matches!(self.on_pad(room, at), On::Handle(_))
        };
        (pad.bounds.contains(at) || handle()).then_some(room)
    }

    /// The lane's points as they are drawn: as a gesture would leave them, while there is one.
    pub(super) fn shown<'s>(&'s self, state: &'s State) -> &'s [Breakpoint] {
        let drag = self.drag(state);
        let preview = drag.and_then(|drag| drag.gesture.preview());
        let preview = preview.or(state.hand.preview());
        preview.unwrap_or(&self.chosen.points)
    }

    fn course<'s>(&self, points: &'s [Breakpoint]) -> Course<'s> {
        let extent = crate::inspector::clip_markers::extent(&self.clip, self.signature);
        let step = (self.grid != Grid::Off).then(|| self.grid.ticks());
        Course::new(self.axes(), points, BeatTime(0)..extent, step)
    }

    fn axes(&self) -> &[LaneNumber] {
        &self.chosen.row.lane.numbers
    }

    /// Where the points `chosen` stand, with their places in the lane.
    pub(super) fn stand(&self, room: Room, points: &[Breakpoint], chosen: &[usize]) -> Vec<Point> {
        let points = chosen.iter().filter_map(|index| points.get(*index));
        points
            .map(|point| room.point(pad_gesture::place(self.axes(), point)))
            .collect()
    }

    /// The box around several points, and its handles: none on an axis where they stand in a line.
    pub(super) fn figure(places: &[Point]) -> Option<(Rectangle, Vec<(Side, Point)>)> {
        if places.len() < 2 {
            return None;
        }
        let inner = around(places.iter().copied())?;
        let sides = |long: f32| if long > 0.0 { &[-1, 0, 1][..] } else { &[0] };
        let figure = inner.expand(BOX);
        let mut handles = Vec::new();
        for &x in sides(inner.width) {
            for &y in sides(inner.height) {
                if (x, y) != (0, 0) {
                    let at = Point::new(
                        figure.center_x() + f32::from(x) * figure.width / 2.0,
                        // Up is more.
                        figure.center_y() - f32::from(y) * figure.height / 2.0,
                    );
                    handles.push(([x, y], at));
                }
            }
        }
        Some((figure, handles))
    }

    fn on_pad(&self, room: Room, at: Point) -> On {
        let points = &self.chosen.points;
        let chosen = self.lit(None);
        let figure = Self::figure(&self.stand(room, points, &chosen));
        let all: Vec<_> = (0..points.len()).collect();
        let places = self.stand(room, points, &all);
        let near = places.iter().map(|to| to.distance(at)).enumerate();
        let near = near.filter(|(_, off)| *off <= REACH);
        // Of two at one place the later is on top.
        let point = near.min_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
        // A handle stands close to a point in the figure's corner: the nearer of the two is meant.
        let handles = figure.iter().flat_map(|(_, handles)| handles);
        let handles = handles.map(|(side, to)| (*side, to.distance(at)));
        let handles = handles.filter(|(_, off)| *off <= REACH && point.is_none_or(|p| *off < p.1));
        if let Some((side, _)) = handles.min_by(|a, b| a.1.total_cmp(&b.1)) {
            return On::Handle(side);
        }
        if let Some((index, _)) = point {
            return On::Point(index);
        }
        match (figure, chosen.len()) {
            (Some((figure, _)), _) if figure.contains(at) => On::Chosen,
            (None, 1) => On::Chosen,
            _ => On::Nothing,
        }
    }

    /// The pointer and the keys on the pad. None for what isn't its own.
    pub(super) fn pad_update(
        &self,
        state: &mut State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let size = bounds.size();
        let redraw = || canvas::Action::request_redraw().and_capture();
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let at = cursor.position_in(bounds)?;
                let room = self.room_at(size, at)?;
                Some(if self.context.draw {
                    self.pad_stroke(state, room, at)
                } else {
                    self.pad_press(state, size, room, at)
                })
            }
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)) => {
                state.hand.stroke = None;
                let at = cursor.position_in(bounds)?;
                let On::Point(index) = self.on_pad(self.room_at(size, at)?, at) else {
                    return None;
                };
                state.hand = Hand::default();
                Some(Self::from_pad(Action::ContentMenu(menu::Click {
                    key: self.key,
                    revision: self.context.revision,
                    lane: lanes::Identity::Envelope(self.chosen.target.clone()),
                    under: menu::Under::Point(index),
                })))
            }
            canvas::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                let at = Point::new(position.x - bounds.x, position.y - bounds.y);
                if state.hand.stroke.is_some() {
                    self.stroke_to(state, size, at);
                    return Some(redraw());
                }
                let drag = state.hand.drag.as_mut()?;
                drag.drag(self.axes(), at, self.keys());
                let text = self.place_text(drag);
                Some(self.hover_action(state, text).and_capture())
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if state.hand.stroke.is_some() {
                    if let Some(at) = cursor.position() {
                        let at = Point::new(at.x - bounds.x, at.y - bounds.y);
                        self.stroke_to(state, size, at);
                    }
                    let (stroke, _) = state.hand.stroke.take()?;
                    let drawn = stroke.drawn(&self.chosen.row.lane, &self.chosen.points);
                    let lane = self.target();
                    return Some(match drawn {
                        Some(drawn) => Self::from_pad(Action::Draw(Draw::Places { lane, drawn })),
                        // From the clip's own end there is room for none of it.
                        None if stroke.cut() => Self::from_pad(Action::Draw(Draw::NoRoom(lane))),
                        None => redraw(),
                    });
                }
                let mut drag = state.hand.drag.take()?;
                if let Some(at) = cursor.position() {
                    let at = Point::new(at.x - bounds.x, at.y - bounds.y);
                    drag.drag(self.axes(), at, self.keys());
                }
                let alone = state.hand.alone.take().filter(|_| !drag.moved());
                if let Some(index) = alone {
                    return Some(Self::from_pad(self.choose(index)));
                }
                Some(match drag.release() {
                    Some(points) => {
                        state.hover = None;
                        self.reshape(points)
                    }
                    None => self.hover_action(state, None).and_capture(),
                })
            }
            canvas::Event::Mouse(mouse::Event::CursorLeft)
            | canvas::Event::Window(iced::window::Event::Unfocused)
                if state.hand.down() =>
            {
                state.hand = Hand::default();
                Some(self.hover_action(state, None))
            }
            canvas::Event::Window(iced::window::Event::Unfocused) => {
                state.hand.keys = [None; 2];
                state.hand.stepped.take().map(|points| self.reshape(points))
            }
            canvas::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key: Key::Named(Named::Escape),
                ..
            }) if state.hand.preview().is_some() || state.hand.down() => {
                state.hand = Hand::default();
                Some(redraw())
            }
            canvas::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) if self.context.pad => self.pad_key(state, size, (key, *modifiers, *repeat)),
            canvas::Event::Keyboard(iced::keyboard::Event::KeyReleased {
                key: Key::Named(key),
                ..
            }) => {
                let axis = (0..2).find(|axis| state.hand.keys[*axis] == Some(*key))?;
                state.hand.keys[axis] = None;
                if state.hand.keys != [None; 2] {
                    return Some(redraw());
                }
                let points = state.hand.stepped.take()?;
                Some(if points == self.chosen.points {
                    redraw()
                } else {
                    self.reshape(points)
                })
            }
            _ => None,
        }
    }

    /// A press in Draw Mode: over the time selection on this lane, else from the insert marker, or the
    /// first chosen point, or where the clip starts, for as long as the hand takes.
    fn pad_stroke(&self, state: &mut State, room: Room, at: Point) -> canvas::Action<Message> {
        let lane = lanes::Identity::Envelope(self.chosen.target.clone());
        let selection = self.context.content.as_ref();
        let selection = selection.filter(|selection| selection.lanes.contains(&lane));
        let laid = match selection {
            Some(s) if s.picks.is_none() && !s.range.is_empty() => Laid::Over(s.range.clone()),
            _ => {
                let region = self.chosen.region.unwrap_or_else(|| self.clip.region());
                Laid::From {
                    start: selection.map_or(region.start, |s| s.range.start),
                    pace: self.context.tempo / 60.0 * TICKS_PER_BEAT as f64,
                    end: crate::inspector::clip_markers::extent(&self.clip, self.signature),
                }
            }
        };
        let now = crate::gesture_clock::now();
        let stroke = Drawing::new(laid, self.grid.ticks(), now, (at, room.place(at)));
        state.hand = Hand {
            stroke: Some((stroke, None)),
            ..Hand::default()
        };
        Self::from_pad(Action::Focus(self.key))
    }

    /// The stroke goes on to `at`, held to the pad's ranges.
    fn stroke_to(&self, state: &mut State, size: Size, at: Point) {
        let Some(room) = self.pad(size).and_then(|pad| pad.kind.room(pad.bounds)) else {
            return;
        };
        let place = room.place(at).map(|part| part.clamp(0.0, 1.0));
        if let Some((stroke, preview)) = &mut state.hand.stroke {
            stroke.push(crate::gesture_clock::now(), (at, place));
            let points = &self.chosen.points;
            let lane = &self.chosen.row.lane;
            *preview = stroke
                .drawn(lane, points)
                .map(|drawn| drawn.on(lane, points));
        }
    }

    fn pad_press(
        &self,
        state: &mut State,
        size: Size,
        room: Room,
        at: Point,
    ) -> canvas::Action<Message> {
        let on = self.on_pad(room, at);
        let double = state.hand.presses.register(at);
        state.hand.drag = None;
        state.hand.alone = None;
        let mut take = |chosen: Vec<usize>, grip| {
            let points = &self.chosen.points;
            let drag = pad_gesture::Hand::new(points, chosen, grip, at, room.size());
            state.hand.drag = Some(drag);
        };
        let chosen = self.lit(None);
        let action = match on {
            On::Point(index) if self.context.shift_down => Action::PickPoint(self.target(), index),
            On::Point(index) if chosen.len() > 1 && chosen.contains(&index) => {
                take(chosen, Grip::Move);
                state.hand.alone = Some(index);
                Action::Focus(self.key)
            }
            On::Point(index) => {
                take(vec![index], Grip::Move);
                self.choose(index)
            }
            On::Handle(side) => {
                take(chosen, Grip::Stretch(side));
                Action::Focus(self.key)
            }
            On::Chosen | On::Nothing => {
                match double.then(|| self.added(size, room, at)).flatten() {
                    Some(added) => added,
                    None => {
                        if on == On::Chosen {
                            take(chosen, Grip::Move);
                        }
                        Action::Focus(self.key)
                    }
                }
            }
        };
        Self::from_pad(action)
    }

    /// The point a double click at `at` adds, at the time the path passes there. The path and its
    /// timing stay as they were.
    fn added(&self, size: Size, room: Room, at: Point) -> Option<Action> {
        let points = &self.chosen.points;
        let ticks = Route::new(&self.course(points), room).passes(at, REACH)?;
        let commit = self.row_lane(size, 0).add_at(ticks)?;
        Some(Action::SetPoints(
            self.target(),
            commit.points,
            commit.select,
        ))
    }

    /// Chooses one point, and nothing else: the list unchanged is no edit.
    fn choose(&self, index: usize) -> Action {
        Action::SetPoints(self.target(), self.chosen.points.clone(), Some(index))
    }

    fn from_pad(action: Action) -> canvas::Action<Message> {
        canvas::Action::publish(Message::Timeline(Action::OnPad(Box::new(action)))).and_capture()
    }

    fn reshape(&self, points: Vec<Breakpoint>) -> canvas::Action<Message> {
        Self::from_pad(Action::Reshape(self.target(), points))
    }

    /// An arrow on a pad that has the keyboard steps the chosen points' places, and letting go of the
    /// last one held ends the edit.
    fn pad_key(
        &self,
        state: &mut State,
        size: Size,
        (key, modifiers, repeat): (&Key, Modifiers, bool),
    ) -> Option<canvas::Action<Message>> {
        let pad = self.pad(size)?;
        pad.kind.room(pad.bounds)?;
        let chosen = self.lit(None);
        if chosen.is_empty() {
            return None;
        }
        let (axis, up, name) = axis_arrow(key, modifiers)?;
        if state.hand.down() || (repeat && state.hand.keys[axis].is_none()) {
            return Some(canvas::Action::capture());
        }
        state.hand.keys[axis] = Some(name);
        let points = state.hand.stepped.take();
        let points = points.unwrap_or_else(|| self.chosen.points.clone());
        let axes = self.axes();
        let [least, most] = pad_gesture::reach(axes, &points, &chosen);
        let nudge = Nudge::from_spec(&axes[axis].spec).fraction();
        // The side that leads stops the whole figure at the range's end.
        let lead = if up { most[axis] } else { least[axis] };
        let mut by: Place = [0.0; 2];
        by[axis] = nudge.next(lead, up, modifiers.shift()) - lead;
        state.hand.stepped = Some(pad_gesture::moved(axes, &points, &chosen, by));
        Some(canvas::Action::request_redraw().and_capture())
    }

    /// What one point's place reads as while it is dragged.
    fn place_text(&self, drag: &pad_gesture::Hand) -> Option<String> {
        let [index] = drag.chosen[..] else {
            return None;
        };
        let point = &drag.preview()?[index];
        let numbers = 0..self.numbers();
        let texts = numbers.map(|n| self.chosen.on(n).value_text(point.number(n)));
        Some(texts.collect::<Vec<_>>().join(", "))
    }

    pub(super) fn pad_interaction(
        &self,
        state: &State,
        size: Size,
        at: Option<Point>,
    ) -> Option<mouse::Interaction> {
        use mouse::Interaction::{
            Grabbing, ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally,
            ResizingVertically,
        };
        let along = |side: Side| match side {
            [0, _] => ResizingVertically,
            [_, 0] => ResizingHorizontally,
            [x, y] if x == y => ResizingDiagonallyUp,
            _ => ResizingDiagonallyDown,
        };
        if state.hand.stroke.is_some() {
            return Some(mouse::Interaction::Hidden);
        }
        if let Some(drag) = &state.hand.drag {
            return match drag.grip {
                Grip::Stretch(side) => Some(along(side)),
                Grip::Move => drag.moved().then_some(Grabbing),
            };
        }
        let at = at?;
        let room = self.room_at(size, at)?;
        if self.context.draw {
            // The pencil is drawn in its place.
            return Some(mouse::Interaction::Hidden);
        }
        match self.on_pad(room, at) {
            On::Handle(side) => Some(along(side)),
            _ => None,
        }
    }

    pub(super) fn over_pad(&self, size: Size, at: Point) -> bool {
        self.room_at(size, at).is_some()
    }

    pub(super) fn paint_ground(&self, frame: &mut Frame, size: Size) {
        if let Some(pad) = self.pad(size) {
            pad.kind.ground(frame, &self.theme, pad.bounds);
        }
    }

    /// The lane's path over the control, with its points.
    pub(super) fn paint_path(
        &self,
        state: &State,
        renderer: &Renderer,
        size: Size,
    ) -> Option<Geometry> {
        let pad = self.pad(size)?;
        pad.kind.room(pad.bounds)?;
        let course = self.course(self.shown(state));
        let overridden = self.live_chosen.is_some_and(|live| live.overridden());
        let on = (size, pad.bounds);
        Some((state.path).draw(renderer, &self.theme, on, (&course, overridden)))
    }

    /// The control's own mark. On a path it stands where the clip has it now, as the playhead does in
    /// the rows, and the chosen points are ringed; a control whose points have no place on it stands
    /// at the chosen one's.
    pub(super) fn paint_picture(&self, state: &State, frame: &mut Frame, size: Size) {
        let Some(pad) = self.pad(size) else {
            return;
        };
        let points = self.shown(state);
        let room = pad.kind.room(pad.bounds);
        let lit = self.ringed(state);
        let place: Vec<f64> = match lit[..] {
            [index] if room.is_none() && index < points.len() => points[index].numbers().collect(),
            _ => self.held.clone(),
        };
        if place.len() == self.numbers() {
            let at = lane_kind::parts(&self.chosen.row.lane, &place);
            pad.kind.picture(frame, &self.theme, pad.bounds, at);
        }
        let Some(room) = room else {
            return;
        };
        if let Some((stroke, _)) = &state.hand.stroke {
            // The hand's own way, since a coarse grid keeps little of it.
            // Past the clip's end it is dashed, and stays out of the lane.
            for (trail, segments) in stroke.trail().iter().zip([&[][..], &PAST_END]) {
                let mut trail = trail.iter().map(|place| room.point(*place));
                let Some(first) = trail.next() else {
                    continue;
                };
                let way = Path::new(|path| {
                    path.move_to(first);
                    trail.for_each(|at| path.line_to(at));
                });
                let ink = faded(self.theme.control_foreground, detail::NON_EDITABLE_ALPHA);
                let mut line = Stroke::default().with_color(ink).with_width(1.0);
                line.line_dash = LineDash {
                    segments,
                    offset: 0,
                };
                frame.stroke(&way, line);
            }
        }
        let places = self.stand(room, points, &lit);
        for at in &places {
            let ring = Stroke::default()
                .with_color(self.theme.control_foreground)
                .with_width(1.5);
            frame.stroke(&Path::circle(*at, RING_RADIUS), ring);
        }
        if let (true, [at]) = (state.hand.closed(), &places[..]) {
            let ring = Stroke::default()
                .with_color(self.theme.selection_ink)
                .with_width(2.0);
            frame.stroke(&Path::circle(*at, CLOSED), ring);
        }
        if let Some((figure, handles)) = Self::figure(&places) {
            let ink = self.theme.selection_ink;
            frame.outline_dashed(figure, ink, 1.0, &[3.0, 2.0]);
            for (_, at) in handles {
                let corner = Point::new(at.x - HANDLE / 2.0, at.y - HANDLE / 2.0);
                let square = Rectangle::new(corner, Size::new(HANDLE, HANDLE));
                frame.fill_area(square, self.theme.field_background);
                frame.outline(square, ink, 1.0);
            }
        }
        if self.context.pad {
            let pixels = frame.pixels();
            let arm = detail::FOCUS_BRACKET_ARM;
            for bar in crate::control_focus::corner_brackets(pixels, pad.bounds, arm) {
                frame.fill_area(bar, self.theme.focus_stroke);
            }
        }
    }
}
