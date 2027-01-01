//! The last hand on a value has it: on each control that a held arrow and the pointer both move, every order of
//! what a person can do with one arrow and one button, up to `EVENTS` of them, through the control's own
//! `update`.
//!
//! `Told` says what each event ought to do, and knows only the value as it stands: a hand that kept a value of
//! its own and brought it back shows as a difference.
use super::hand_events::{BLUR, EVENT, LIFT, NONE, NOWHERE, PRESS, key, key_up, moved};
use super::xy_pad::MARGIN;
use super::{Control, LIVE_DARK, Nudge, colour, dial, slider, span, xy_pad};
use crate::control_focus::test_registry::{TestHelp, TestKey};
use crate::control_focus::{ControlId, ControlOwner, View};
use crate::gesture_clock::test::Clock;
use Did::*;
use iced::keyboard::key::Named::{self, ArrowRight, ArrowUp};
use iced::widget::canvas::{self, Program};
use iced::{Point, Rectangle, mouse};
use qtable_engine::model::{JointPress, JointRelease, PickedColour, TrackId};
use std::time::{Duration, Instant};

/// The longest order. What is still held at its end is let go of after it.
const EVENTS: usize = 7;

/// What a person does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Did {
    KeyDown,
    Repeat,
    KeyUp,
    Press,
    /// The second press of a double click.
    Again,
    Move,
    LetGo,
    /// The window loses the keyboard.
    Leave,
}
const ALL: [Did; 8] = [KeyDown, Repeat, KeyUp, Press, Again, Move, LetGo, Leave];

/// The one or two numbers of a control, each from 0 to 1.
type Value = [f64; 2];
/// Which of them a hand has.
type Has = [bool; 2];
const FIRST: Has = [true, false];
const SECOND: Has = [false, true];
const BOTH: Has = [true; 2];

/// How far to the right and up a press that jumps stands from the handle, and one move goes.
const JUMP: f64 = 0.1;
const MOVE: f64 = 0.03;

#[derive(Clone, Copy, Debug)]
struct Said {
    set: [Option<f64>; 2],
    done: bool,
}
fn change(set: [Option<f64>; 2]) -> Option<Said> {
    Some(Said { set, done: false })
}
fn release(set: [Option<f64>; 2]) -> Option<Said> {
    Some(Said { set, done: true })
}

/// A control as it is hosted.
trait Played {
    fn show(&mut self, value: Value);
    fn send(&mut self, event: &canvas::Event, cursor: mouse::Cursor) -> Option<Said>;
}

struct Board<P: Program<Option<Said>>, S> {
    program: P,
    state: P::State,
    bounds: Rectangle,
    show: S,
}
impl<P: Program<Option<Said>>, S: Fn(&mut P, Value)> Played for Board<P, S> {
    fn show(&mut self, value: Value) {
        (self.show)(&mut self.program, value);
    }
    fn send(&mut self, event: &canvas::Event, cursor: mouse::Cursor) -> Option<Said> {
        let action = (self.program).update(&mut self.state, event, self.bounds, cursor);
        action.and_then(|action| action.into_inner().0).flatten()
    }
}
fn board<P: Program<Option<Said>> + 'static>(
    program: P,
    bounds: Rectangle,
    show: impl Fn(&mut P, Value) + 'static,
) -> Box<dyn Played> {
    let state = P::State::default();
    Box::new(Board {
        program,
        state,
        bounds,
        show,
    })
}

/// A control, and how its hands take it.
struct Case {
    name: &'static str,
    new: fn() -> Box<dyn Played>,
    start: Value,
    /// Where a press takes `drag` with the control at a value. A hundredth is a pixel, to the right and up.
    place: fn(Value, Has) -> Point,
    /// The arrows, held as one.
    keys: &'static [Named],
    key: Has,
    drag: Has,
    /// The arrows move what the last press took, which was `key` before the order began.
    taken: bool,
    /// The pointer goes across alone, and not up too.
    level: bool,
    jumps: bool,
    home: Option<Value>,
    springs: Option<Value>,
}

fn id() -> ControlId<TestKey> {
    ControlId::action(View::Track, "played", ControlOwner::Track(TrackId(1)))
}

fn new_slider() -> Box<dyn Played> {
    let program = slider::Hosted {
        control: Control::new(id(), TestHelp::SurfaceValue, slider::Slider::default())
            .default_to(0.5),
        theme: LIVE_DARK,
        focused: true,
        shift: false,
        on_change: |at| change([Some(at), None]),
        on_release: |at| release([Some(at), None]),
    };
    board(program, square(0.0), |slider, value| {
        slider.control.kind.fraction = value[0];
    })
}

fn new_dial() -> Box<dyn Played> {
    let program = dial::Hosted {
        control: Control::new(id(), TestHelp::SurfaceValue, dial::Dial::default()).default_to(0.5),
        theme: LIVE_DARK,
        focused: true,
        shift: false,
        on_change: |at| change([Some(at), None]),
        on_release: |at| release([Some(at), None]),
    };
    board(program, square(0.0), |dial, value| {
        dial.control.kind.fraction = value[0];
    })
}

const HOME: Value = [0.45, 0.55];

fn new_pad(press: JointPress, release_: JointRelease) -> Box<dyn Played> {
    let kind = xy_pad::XyPad {
        at: [0.0; 2],
        default: HOME,
        nudge: [Nudge::NORMALIZED; 2],
        press,
        release: release_,
        clip: None,
        moved: [None; 2],
    };
    let program = xy_pad::Hosted {
        control: Control::new(id(), TestHelp::SurfaceNumber, kind),
        theme: LIVE_DARK,
        focused: true,
        shift: false,
        live: true,
        path: None,
        on_change: change,
        on_release: release,
        figures: [None; 2],
        on_figure: |_| None,
    };
    board(program, square(MARGIN), |pad, value| {
        pad.control.kind.at = value;
    })
}

fn new_colour(part: colour::Part) -> Box<dyn Played> {
    let of = move |colour: PickedColour| match part {
        colour::Part::Field => [Some(colour.hue / 360.0), Some(colour.saturation)],
        colour::Part::Brightness => [Some(colour.brightness), None],
        colour::Part::Alpha => [Some(colour.alpha), None],
    };
    let kind = colour::Picker {
        part,
        colour: PickedColour::new(0.0, 0.0, 0.0),
        clip: None,
        course: None,
        in_popup: false,
    };
    let program = colour::PickerHost {
        control: Control::new(id(), TestHelp::SurfaceNumber, kind),
        theme: LIVE_DARK,
        focused: true,
        shift: false,
        live: true,
        on_pick: move |picked| match picked {
            colour::Picked::Change(colour) => change(of(colour)),
            colour::Picked::Release(colour) => release(of(colour)),
            colour::Picked::Home => release(HOME.map(Some)),
        },
    };
    board(program, square(0.0), move |host, [first, second]| {
        let colour = &mut host.control.kind.colour;
        match part {
            colour::Part::Field => (colour.hue, colour.saturation) = (first * 360.0, second),
            colour::Part::Brightness => colour.brightness = first,
            colour::Part::Alpha => colour.alpha = first,
        }
    })
}

fn new_span() -> Box<dyn Played> {
    let kind = span::Span {
        ends: [0.0; 2],
        nudge: Nudge::NORMALIZED,
        clip: None,
        figures: ["", ""].map(Into::into),
        drawn: [false; 2],
        room: 36.0,
        moved: [None; 2],
    };
    let set = |set| match set {
        span::Set::Low(low) => [Some(low), None],
        span::Set::High(high) => [None, Some(high)],
        span::Set::Slide { low, width } => [Some(low), Some(low + width)],
        span::Set::Home => [Some(0.0), Some(1.0)],
    };
    let program = span::Hosted {
        control: Control::new(id(), TestHelp::SurfaceNumber, kind),
        theme: LIVE_DARK,
        focused: true,
        shift: false,
        live: true,
        on_change: move |to| change(set(to)),
        on_release: move |to| release(set(to)),
        on_grip: |_| None,
        on_figure: |_| None,
    };
    let well = Rectangle {
        width: 102.0,
        height: 20.0,
        ..Rectangle::default()
    };
    board(program, well, |span, value| {
        span.control.kind.ends = value;
    })
}

/// A hundred pixels each way, inside `margin`.
fn square(margin: f32) -> Rectangle {
    let side = 100.0 + 2.0 * margin;
    Rectangle {
        width: side,
        height: side,
        ..Rectangle::default()
    }
}

/// On the handle.
fn on_pad([x, y]: Value, _: Has) -> Point {
    Point::new(MARGIN + 100.0 * x as f32, MARGIN + 100.0 * (1.0 - y as f32))
}
fn on_field([x, y]: Value, _: Has) -> Point {
    Point::new(100.0 * x as f32, 100.0 * (1.0 - y as f32))
}

/// A little outside an end, or midway between the two.
fn on_span([low, high]: Value, has: Has) -> Point {
    let hundredth = match has {
        BOTH => 50.0 * (low + high) as f32,
        FIRST => 100.0 * low as f32 - 3.0,
        _ => 100.0 * high as f32 + 3.0,
    };
    Point::new(1.0 + hundredth.clamp(0.0, 100.0), 10.0)
}

fn cases() -> Vec<Case> {
    let one = Case {
        name: "slider",
        new: new_slider,
        // Low, as presses and moves only go up.
        start: [0.3; 2],
        place: |_, _| Point::new(20.0, 50.0),
        keys: &[ArrowUp],
        key: FIRST,
        drag: FIRST,
        taken: false,
        level: false,
        jumps: false,
        home: Some([0.5, 0.3]),
        springs: None,
    };
    let pad = || Case {
        name: "pad",
        new: || new_pad(JointPress::Drag, JointRelease::Stay),
        place: on_pad,
        key: SECOND,
        drag: BOTH,
        home: Some(HOME),
        ..one
    };
    let field = || Case {
        name: "colour field",
        new: || new_colour(colour::Part::Field),
        place: on_field,
        jumps: true,
        ..pad()
    };
    let mut cases = vec![
        Case {
            name: "dial",
            new: new_dial,
            ..one
        },
        pad(),
        Case {
            name: "pad, a drag straight across",
            level: true,
            ..pad()
        },
        Case {
            name: "pad, two arrows",
            keys: &[ArrowUp, ArrowRight],
            key: BOTH,
            ..pad()
        },
        Case {
            name: "pad that jumps",
            new: || new_pad(JointPress::Jump, JointRelease::Stay),
            jumps: true,
            home: None,
            ..pad()
        },
        Case {
            name: "pad that springs",
            new: || new_pad(JointPress::Drag, JointRelease::Spring),
            springs: Some(HOME),
            ..pad()
        },
        field(),
        Case {
            name: "colour field, two arrows",
            keys: &[ArrowUp, ArrowRight],
            key: BOTH,
            ..field()
        },
        Case {
            name: "colour strip",
            new: || new_colour(colour::Part::Brightness),
            jumps: true,
            home: Some(HOME),
            place: on_field,
            ..one
        },
    ];
    for (name, key, drag) in [
        ("span, low and low", FIRST, FIRST),
        ("span, low and high", FIRST, SECOND),
        ("span, low and the slide", FIRST, BOTH),
        ("span, high and low", SECOND, FIRST),
        ("span, high and high", SECOND, SECOND),
        ("span, high and the slide", SECOND, BOTH),
        ("span, the slide and low", BOTH, FIRST),
        ("span, the slide and high", BOTH, SECOND),
        ("span, the slide and the slide", BOTH, BOTH),
    ] {
        cases.push(Case {
            name,
            new: new_span,
            start: [0.3, 0.7],
            place: on_span,
            key,
            drag,
            taken: true,
            home: Some([0.0, 1.0]),
            ..one
        });
    }
    cases.insert(0, one);
    cases
}

/// What a person holds, and what ought to have come of it.
#[derive(Clone)]
struct Told<'a> {
    case: &'a Case,
    value: Value,
    /// What the arrows move next, and what the held ones have.
    takes: Has,
    held: Option<Has>,
    drag: Option<Drag>,
    key_down: bool,
    button_down: bool,
    pointer: Point,
    /// The value at the last press, while a second one there makes a double click.
    clicked: Option<Value>,
}
#[derive(Clone)]
struct Drag {
    from: Value,
    moves: f64,
    set: bool,
}

impl<'a> Told<'a> {
    fn new(case: &'a Case) -> Self {
        Self {
            case,
            value: case.start,
            takes: case.key,
            held: None,
            drag: None,
            key_down: false,
            button_down: false,
            pointer: Point::ORIGIN,
            clicked: None,
        }
    }

    /// Whether a person could do it now, and it could make a difference.
    fn could(&self, did: Did) -> bool {
        match did {
            KeyDown => !self.key_down,
            Repeat | KeyUp => self.key_down,
            Press => !self.button_down,
            Again => !self.button_down && self.clicked.is_some(),
            // A pointer that drags nothing is not listened to.
            Move => self.drag.is_some(),
            LetGo => self.button_down,
            Leave => self.held.is_some() || self.drag.is_some(),
        }
    }

    /// `from` with `by` added to what is in the hand, as far as that goes.
    fn stepped(&self, from: Value, has: Has, by: Value) -> Value {
        let [low, high] = from;
        let span = self.case.taken;
        if span && has == BOTH {
            let by = by[0].clamp(-low, 1.0 - high);
            return [low + by, high + by];
        }
        let limits = if span {
            [[0.0, high], [low, 1.0]]
        } else {
            [[0.0, 1.0]; 2]
        };
        std::array::from_fn(|at| {
            let by = if has[at] { by[at] } else { 0.0 };
            (from[at] + by).clamp(limits[at][0], limits[at][1])
        })
    }

    /// The pointer goes `by` to the right and up, and says how far that is.
    fn goes(&mut self, by: f64) -> Value {
        let by = [by, if self.case.level { 0.0 } else { by }];
        self.pointer.x += 100.0 * by[0] as f32;
        self.pointer.y -= 100.0 * by[1] as f32;
        by
    }

    /// The pointer has set the numbers it `has`: arrows that had one of them have nothing more.
    fn takes_over(&mut self, has: Has) {
        let shares = |held: &Has| (0..2).any(|at| held[at] && has[at]);
        self.held = self.held.filter(|held| !shares(held));
    }

    fn springs(&mut self, has: Has) {
        if let Some(home) = self.case.springs {
            self.value = std::array::from_fn(|at| if has[at] { home[at] } else { self.value[at] });
        }
    }

    fn drag_ends(&mut self) {
        if self.drag.take().is_some_and(|drag| drag.set) {
            self.springs(self.case.drag);
        }
    }

    fn arrows_end(&mut self) {
        if let Some(held) = self.held.take() {
            self.springs(held);
        }
    }

    fn does(&mut self, did: Did) {
        let case = self.case;
        match did {
            KeyDown | Repeat => {
                self.key_down = true;
                if self.drag.is_some() {
                    return;
                }
                if did == KeyDown {
                    self.held = Some(self.takes);
                }
                if let Some(held) = self.held {
                    self.value = self.stepped(self.value, held, [0.01; 2]);
                }
            }
            KeyUp => {
                self.key_down = false;
                self.arrows_end();
            }
            Press | Again => {
                self.button_down = true;
                if let (Again, Some(home)) = (did, case.home) {
                    self.clicked = None;
                    self.value = home;
                    self.takes_over(BOTH);
                    return;
                }
                if did == Press {
                    self.pointer = (case.place)(self.value, case.drag);
                }
                if case.taken {
                    self.takes = case.drag;
                }
                if case.jumps {
                    self.value = match self.clicked.filter(|_| did == Again) {
                        Some(there) => there,
                        None => {
                            let by = self.goes(JUMP);
                            self.stepped(self.value, case.drag, by)
                        }
                    };
                    self.takes_over(case.drag);
                }
                self.clicked = (did == Press).then_some(self.value);
                self.drag = Some(Drag {
                    from: self.value,
                    moves: 0.0,
                    set: case.jumps,
                });
            }
            Move => {
                self.clicked = None;
                let by = self.goes(MOVE);
                let Some(mut drag) = self.drag.take() else {
                    return;
                };
                drag.moves += 1.0;
                let to = self.stepped(drag.from, case.drag, by.map(|by| drag.moves * by));
                if to != self.value {
                    self.value = to;
                    drag.set = true;
                    self.takes_over(case.drag);
                }
                self.drag = Some(drag);
            }
            LetGo => {
                self.button_down = false;
                self.drag_ends();
            }
            Leave => {
                self.drag_ends();
                self.arrows_end();
            }
        }
    }
}

/// Plays `order` and then lets everything go. Says what went wrong, and at which event.
/// The control hears that it is `redrawn` after each thing it says, or else the next event comes before that.
fn play(case: &Case, order: &[Did], redrawn: bool) -> Result<(), String> {
    let clock = Clock::new();
    let mut control = (case.new)();
    let mut told = Told::new(case);
    let (mut shown, mut sent) = (case.start, case.start);
    control.show(case.start);
    let mut say = |event: &canvas::Event, cursor| {
        let mut said = control.send(event, cursor);
        let first = said;
        while let Some(Said { set, done }) = said {
            for at in 0..2 {
                shown[at] = set[at].unwrap_or(shown[at]);
                if done {
                    sent[at] = set[at].unwrap_or(sent[at]);
                }
            }
            control.show(shown);
            let redraw = iced::window::Event::RedrawRequested(Instant::now());
            said =
                (redrawn.then(|| control.send(&canvas::Event::Window(redraw), cursor))).flatten();
        }
        (first, shown, sent)
    };
    if case.taken {
        let there = mouse::Cursor::Available((case.place)(case.start, case.key));
        say(&PRESS, there);
        say(&LIFT, there);
    }
    for at in 0.. {
        let did = match order.get(at) {
            Some(did) => *did,
            None if told.button_down => LetGo,
            None if told.key_down => KeyUp,
            None => return Ok(()),
        };
        let had = told.held;
        told.does(did);
        clock.advance(if did == Press {
            Duration::from_secs(1)
        } else {
            EVENT
        });
        let there = mouse::Cursor::Available(told.pointer);
        let arrows =
            |event: fn(Named) -> canvas::Event| case.keys.iter().map(move |key| event(*key));
        let events: Vec<_> = match did {
            KeyDown => arrows(|name| key(name, NONE, false)).collect(),
            Repeat => arrows(|name| key(name, NONE, true)).collect(),
            KeyUp => arrows(key_up).collect(),
            Press | Again => vec![PRESS],
            Move => vec![moved(there)],
            LetGo => vec![LIFT],
            Leave => vec![BLUR],
        };
        let cursor = if did == Leave { NOWHERE } else { there };
        let mut now = (None, case.start, case.start);
        for event in events {
            now = say(&event, cursor);
            if redrawn && matches!(did, Repeat | KeyUp) && had.is_none() && now.0.is_some() {
                return Err(format!("{did:?}, event {}, says {:?}", at + 1, now.0));
            }
        }
        let (_, shown, sent) = now;
        let far = |a: Value, b: Value| (0..2).any(|at| (a[at] - b[at]).abs() > 1e-4);
        let still = told.held.is_none() && told.drag.is_none();
        let over = still && at + 1 >= order.len() && !told.button_down && !told.key_down;
        if (redrawn || over) && far(shown, told.value) {
            let ought = told.value;
            return Err(format!(
                "{did:?}, event {}, leaves {shown:.3?}, not {ought:.3?}",
                at + 1
            ));
        }
        if (redrawn && still || over) && far(sent, shown) {
            return Err(format!(
                "{did:?}, event {}, shows {shown:.3?} and has sent {sent:.3?}",
                at + 1
            ));
        }
    }
    unreachable!()
}

/// Every order of `count` events.
fn orders(case: &Case, count: usize) -> Vec<Vec<Did>> {
    let mut all = vec![(Vec::new(), Told::new(case))];
    for _ in 0..count {
        let next = all.iter().flat_map(|(order, told)| {
            ALL.into_iter().filter(|did| told.could(*did)).map(|did| {
                let (mut order, mut told) = (order.clone(), told.clone());
                order.push(did);
                told.does(did);
                (order, told)
            })
        });
        all = next.collect();
    }
    all.into_iter().map(|(order, _)| order).collect()
}

/// The shortest orders come first, so what fails is the least that does.
fn first_failure(case: &Case) -> Result<usize, String> {
    let mut tried = 0;
    for count in 1..=EVENTS {
        for order in orders(case, count) {
            for redrawn in [true, false] {
                play(case, &order, redrawn)
                    .map_err(|why| format!("{}: {order:?}: {why}", case.name))?;
            }
            tried += 1;
        }
    }
    Ok(tried)
}

#[test]
fn the_last_hand_on_a_value_has_it_in_every_order() {
    // The clock of a gesture is a thread's own.
    let cases: Vec<_> = (cases().into_iter())
        .map(|case| std::thread::spawn(move || first_failure(&case)))
        .collect();
    let results = cases.into_iter().map(|case| case.join().unwrap());
    let (tried, failed): (Vec<_>, Vec<_>) = results.partition(Result::is_ok);
    let failed: Vec<_> = failed.into_iter().filter_map(Result::err).collect();
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
    let tried: Vec<_> = tried.into_iter().flatten().collect();
    println!("{} orders: {tried:?}", tried.iter().sum::<usize>());
    assert!(tried.iter().all(|orders| *orders > 1000), "{tried:?}");
}
