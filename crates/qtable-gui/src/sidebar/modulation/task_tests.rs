//! The six tasks the design's mock was measured by (2026-12-31), done in the window and counted as it counted them:
//! a click, a double click, a key, a number typed, a pull and a scroll are one move each.
//!
//! A finger is counted as the system hands its touches on, which is as a mouse: a press and hold is a right click.
//! It has no keys, and pulls a number where a hand at a keyboard types it.
use super::tests::{Rig, rig};
use super::*;
use crate::control_focus::View;
use crate::drafts::{ControlId, DraftKey, LfoField};
use iced::keyboard::{Key as Pressed, key::Named};
use iced::mouse::{Button, Event::*, ScrollDelta};
use iced::{Event, Point, Rectangle, Size};
use qtable_engine::edit::{PickedNumber, RemapEdit};
use qtable_engine::model::{ChainGap, NewDevice};

#[derive(Clone, Copy, Debug, PartialEq)]
enum By {
    Mouse,
    Finger,
}

/// By what, in a window how wide.
type Start = (By, f32);

struct Hand {
    rig: Rig,
    by: By,
    moves: usize,
}

/// The mock's set, the Browser open in the column, and an LFO after Lights that moves each of `joined` so far.
fn hand((by, width): Start, joined: &[(&str, f64)]) -> Hand {
    let mut rig = rig();
    let track = rig.lights;
    let fog = rig.app().project().track(track).unwrap().devices[1].id;
    let kind = NewDevice::Remap;
    let at = Some(ChainGap::Before(fog));
    rig.edit(ProjectEdit::AddDevice { track, kind, at });
    let device = rig.app().project().track(track).unwrap().devices[1].id;
    let number = |argument, name: &str| PickedNumber {
        argument,
        name: name.into(),
        range: Some([0.0, 1.0]),
        came: None,
    };
    let edit = RemapEdit::Pick {
        messages: "/pad/xy".into(),
        numbers: vec![number(1, "x"), number(2, "y")],
    };
    rig.edit(ProjectEdit::EditRemap { device, edit });
    rig.name();
    if let Some(((first, _), rest)) = joined.split_first() {
        let target = rig.target(first);
        let kind = NewDevice::Lfo;
        rig.edit(ProjectEdit::AddModulator { target, kind });
        let device = rig.app().project().modulators().next().unwrap().1.id;
        let rest = rest.iter().map(|(name, _)| rig.target(name)).collect();
        let edit = ModulationEdit::AddRows(rest);
        rig.edit(ProjectEdit::EditModulation { device, edit });
        for (row, (_, depth)) in rig.rows().iter().zip(joined) {
            let action = lfo_face::Action::Set(device, LfoField::Depth(row.id), *depth);
            lfo_face::perform(rig.app(), action);
        }
    }
    // As the mock's set stands: each editor shut.
    let project = rig.app().project();
    let devices = project.every_strip().flat_map(|track| &track.devices);
    let devices: Vec<_> = devices.map(|device| device.id).collect();
    for device in devices {
        let expanded = false;
        rig.edit(ProjectEdit::SetDeviceExpanded { device, expanded });
    }
    rig.window
        .resize(Size::new(width, crate::dividers::DEFAULT_WINDOW.height));
    rig.tab(ColumnView::Browser);
    rig.select_track(track);
    Hand { rig, by, moves: 0 }
}

impl Hand {
    fn lfo(&self) -> DeviceId {
        self.rig
            .window
            .app
            .project()
            .modulators()
            .next()
            .unwrap()
            .1
            .id
    }

    fn click(&mut self, at: Point) {
        self.rig.window.rest();
        self.rig.window.click(at);
        self.moves += 1;
    }

    fn title(&mut self, device: DeviceId) {
        let at = self.rig.window.title(device);
        self.click(at);
    }

    fn tab(&mut self) {
        let mod_tab = ControlId::action(
            View::Browser,
            "Mod",
            crate::control_focus::ControlOwner::Song,
        );
        let at = self.rig.window.bounds(mod_tab).center();
        self.click(at);
    }

    fn press(&mut self, name: &str) {
        self.rig.press(name);
        self.moves += 1;
    }

    /// The control's menu, and a choice from it.
    fn menu(&mut self, name: &str, label: &str) {
        self.rig.menu(name, label);
        self.moves += 2;
    }

    fn scroll(&mut self, position: Point, delta: ScrollDelta) {
        self.rig.window.cursor = position;
        for event in [CursorMoved { position }, WheelScrolled { delta }] {
            self.rig.window.event(Event::Mouse(event));
        }
        self.moves += 1;
    }

    /// Scrolls the list to the row, if it has to.
    fn see(&mut self, line: &str) {
        let (list, _) = self.rig.viewport();
        let place = self.rig.unclipped(line);
        let below = place.y + place.height - (list.y + list.height);
        if below > 0.0 {
            let y = -below.ceil();
            self.scroll(list.center(), ScrollDelta::Pixels { x: 0.0, y });
        }
    }

    fn row(&mut self, line: &str) {
        self.see(line);
        self.rig.click(line);
        self.moves += 1;
    }

    fn twice(&mut self, line: &str) {
        self.see(line);
        self.rig.double_click(line);
        self.moves += 1;
    }

    /// A row's Depth in `view`, set to `depth`: typed, or pulled there.
    fn depth(&mut self, view: View, row: u32, depth: f64) {
        let field = DraftKey::Lfo(self.lfo(), LfoField::Depth(row));
        let id = ControlId::field(view, field);
        // The window's bounds are those of a chain not scrolled, and the inspector's are its own.
        let scrolled = |rig: &mut Rig| match view {
            View::Track => rig.chain_offset(),
            _ => iced::Vector::ZERO,
        };
        let by = scrolled(&mut self.rig);
        let place = self.rig.window.bounds(id).center();
        let mut at = place - by;
        let size = self.rig.window.size();
        if at.x > size.width - 10.0 {
            // Over the title bars, where nothing else takes the wheel.
            let position = Point::new(size.width / 2.0, self.rig.window.title(self.lfo()).y);
            let x = size.width - 100.0 - at.x;
            self.scroll(position, ScrollDelta::Pixels { x, y: 0.0 });
            at = place - scrolled(&mut self.rig);
        }
        assert!(
            Rectangle::with_size(size).contains(at),
            "Depth is out of sight at {at:?}"
        );
        if self.by == By::Mouse {
            self.click(at);
            self.rig.window.type_text(&depth.to_string());
            self.rig.window.key(Pressed::Named(Named::Enter));
            self.moves += 1;
            return;
        }
        let window = &mut self.rig.window;
        window.rest();
        window.cursor = at;
        window.event(Event::Mouse(CursorMoved { position: at }));
        window.event(Event::Mouse(ButtonPressed(Button::Left)));
        let id = row;
        let held = |rig: &Rig| rig.rows().iter().find(|row| row.id == id).unwrap().depth;
        for pulled in 1..200 {
            let left = depth - held(&self.rig);
            if left.abs() < 0.005 {
                break;
            }
            let position = at - iced::Vector::new(0.0, pulled as f32 * left.signum() as f32);
            self.rig.window.cursor = position;
            self.rig
                .window
                .event(Event::Mouse(CursorMoved { position }));
        }
        let up = ButtonReleased(Button::Left);
        self.rig.window.event(Event::Mouse(up));
        self.moves += 1;
    }

    /// Takes the selected row off: Delete, or the inspector's × without a keyboard.
    fn remove(&mut self) {
        match self.by {
            By::Mouse => {
                self.rig.window.key(Pressed::Named(Named::Delete));
                self.moves += 1;
            }
            By::Finger => {
                let owner = crate::control_focus::ControlOwner::Song;
                let remove = ControlId::action(View::Modulation, "remove", owner);
                let at = self.rig.window.bounds(remove).center();
                self.click(at);
            }
        }
    }

    /// What is moved, by name, and how far.
    fn ends(&self, moved: &[(&str, f64)]) {
        let rows = self.rig.rows();
        let rows = rows.iter().map(|row| (row.target.clone(), row.depth));
        let wanted = moved
            .iter()
            .map(|(name, depth)| (self.rig.target(name), *depth));
        let near =
            |a: &(FieldRef, f64), b: &(FieldRef, f64)| a.0 == b.0 && (a.1 - b.1).abs() < 0.006;
        let (rows, wanted): (Vec<_>, Vec<_>) = (rows.collect(), wanted.collect());
        assert!(
            rows.len() == wanted.len() && rows.iter().zip(&wanted).all(|(a, b)| near(a, b)),
            "{rows:?}"
        );
    }
}

/// Dimmer sways by 0.15 with a new LFO.
fn sway(start: Start) -> usize {
    let mut hand = hand(start, &[]);
    hand.menu("Dimmer", "New LFO");
    hand.depth(View::Track, 1, 0.15);
    hand.ends(&[("Dimmer", 0.15)]);
    hand.moves
}

/// The LFO moves the pad's X too, and not its Y.
fn half_a_pad(start: Start) -> usize {
    let mut hand = hand(start, &[("Dimmer", 0.25)]);
    // The first list of the pad's menu is its X's.
    hand.menu("Beam X", "LFO");
    hand.ends(&[("Dimmer", 0.25), ("Beam X", 0.25)]);
    hand.moves
}

/// Three controls that don't show: scrolled away, in a shut editor, and on another track.
fn hidden(start: Start) -> usize {
    let mut hand = hand(start, &[("Dimmer", 0.25)]);
    hand.title(hand.lfo());
    hand.tab();
    hand.twice("+LFO | Fog \u{b7} Density");
    let remap = "+LFO | Remap \u{b7} all 6";
    hand.see(remap);
    hand.rig.open(remap);
    hand.moves += 1;
    hand.twice("+LFO |   x Out End");
    let lamps = "+LFO | All 8";
    hand.see(lamps);
    hand.rig.open(lamps);
    hand.moves += 1;
    hand.twice("+LFO |   Lamp 3");
    let rows = hand.rig.rows();
    let names = ["Dimmer", "Density", "x Out End", "Lamp 3"];
    let targets = names.map(|name| hand.rig.target(name));
    assert!(rows.iter().map(|row| &row.target).eq(&targets));
    hand.moves
}

fn eight_lamps(start: Start) -> usize {
    let mut hand = hand(start, &[("Dimmer", 0.25)]);
    hand.title(hand.lfo());
    hand.tab();
    hand.twice("+LFO | All 8");
    assert_eq!(hand.rig.rows().len(), 9);
    hand.moves
}

fn two_on_one(start: Start) -> usize {
    let mut hand = hand(start, &[("Dimmer", 0.25)]);
    hand.menu("Dimmer", "New LFO");
    hand.ends(&[("Dimmer", 0.25), ("Dimmer", 0.25)]);
    hand.moves
}

const BOTH: [(&str, f64); 2] = [("Dimmer", 0.25), ("Haze", 0.1)];

/// Haze swings wider and Dimmer is let go, on the LFO's own face.
fn wider_on_the_face(start: Start) -> usize {
    let mut hand = hand(start, &BOTH);
    hand.depth(View::Track, 2, 0.2);
    let dimmer = hand.rig.lfo_row(hand.lfo(), 1);
    hand.rig.window.rest();
    hand.rig.window.choose_in_menu(dimmer, "Remove");
    hand.moves += 2;
    hand.ends(&[("Haze", 0.2)]);
    hand.moves
}

/// The same from the controls, by the tab alone.
fn wider_from_the_controls(start: Start) -> usize {
    let mut hand = hand(start, &BOTH);
    hand.menu("Haze", "Show in Mod");
    hand.row("LFO | Haze");
    hand.depth(View::Modulation, 2, 0.2);
    hand.press("Dimmer");
    hand.row("LFO | Dimmer");
    hand.remove();
    hand.ends(&[("Haze", 0.2)]);
    hand.moves
}

type Task = (&'static str, fn(Start) -> usize, [usize; 2]);

/// Each with the fewest moves found in the mock, by mouse and by finger.
const TASKS: [Task; 6] = [
    ("sway", sway, [4, 3]),
    ("half a pad", half_a_pad, [2, 2]),
    ("three hidden", hidden, [7, 7]),
    ("eight lamps", eight_lamps, [3, 3]),
    ("two on one", two_on_one, [2, 2]),
    ("wider, and one off", wider_on_the_face, [5, 4]),
];

fn both(task: fn(Start) -> usize, width: f32) -> [usize; 2] {
    [By::Mouse, By::Finger].map(|by| task((by, width)))
}

#[test]
fn the_mocks_six_tasks_take_no_more_moves_than_in_the_mock() {
    for (name, task, mock) in TASKS {
        let took = both(task, 1440.0);
        println!("{name}: {took:?}, the mock {mock:?}");
        assert!(took[0] <= mock[0] && took[1] <= mock[1], "{name}: {took:?}");
    }
    // The mock starts the last at the marks on the controls, which the window has none of yet.
    let took = both(wider_from_the_controls, 1440.0);
    println!("wider, and one off, by the tab alone: {took:?}");
    assert_eq!(took, [8, 7]);
}

#[test]
fn nor_do_they_in_a_window_of_the_first_size() {
    let width = crate::dividers::DEFAULT_WINDOW.width;
    for (name, task, mock) in TASKS {
        let took = both(task, width);
        println!("{name}: {took:?} at {width}, the mock {mock:?}");
        assert!(took[0] <= mock[0] && took[1] <= mock[1], "{name}: {took:?}");
        if name == "sway" {
            assert_eq!(took, mock);
        }
    }
}
