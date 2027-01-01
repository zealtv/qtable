//! What a control's menu offers under Modulate with, and what each row of it does.
use super::*;
use crate::context_menu::{MenuTarget, OpenMenu, current_entries};
use crate::device_chain::lfo_face::tests::{
    Moved, another_track, define, moved, phase, surface_with, surface_with_numbers,
};
use crate::device_chain::typing_tests::Window;
use crate::info::{EntryRef, Subject};
use iced::advanced::widget::{Operation, operation};
use iced::keyboard::{Key, key::Named};
use iced::{Point, Rectangle, Size, Vector};
use qtable_engine::edit::DefinitionEdit;
use qtable_engine::model::{EntryKey, ModulationRow};

fn menu_of(app: &App, target: &FieldRef) -> MenuTarget {
    let entry = EntryRef::Parameter(target.parameter.clone());
    MenuTarget::Argument {
        subject: Subject::SurfaceField(entry, target.field.clone()),
        revision: app.engine.project_revision(),
    }
}

/// The headings, each with the rows under it.
fn lists(app: &App, target: &FieldRef) -> Vec<(&'static str, Vec<String>)> {
    let mut lists: Vec<(&'static str, Vec<String>)> = Vec::new();
    for entry in current_entries(app, menu_of(app, target)) {
        match (entry, lists.last_mut()) {
            (Entry::Heading(heading), _) => lists.push((heading, Vec::new())),
            (Entry::Choice { label, .. }, Some((_, rows))) => rows.push(label),
            _ => {}
        }
    }
    lists
}

fn choose(app: &mut App, target: &FieldRef, heading: &str, label: &str) {
    let mut under = "";
    let message = current_entries(app, menu_of(app, target))
        .into_iter()
        .find_map(|entry| match entry {
            Entry::Heading(now) => {
                under = now;
                None
            }
            Entry::Choice {
                label: row,
                message,
                ..
            } if under == heading && row == label => Some(message),
            _ => None,
        });
    let _ = crate::update::update(app, message.expect("the menu offers it"));
}

fn targets(rows: &[ModulationRow]) -> Vec<&FieldRef> {
    rows.iter().map(|row| &row.target).collect()
}

#[test]
fn a_second_control_joins_an_lfo_from_its_own_menu() {
    let Moved {
        mut window,
        lfo,
        controls,
        ..
    } = moved(2, 1);
    let app = &mut window.app;
    let new = "New LFO".to_owned();
    // The first is moved by the only LFO, so its menu offers a new one alone.
    assert_eq!(
        lists(app, &controls[0]),
        [("Modulate with", vec![new.clone()])]
    );
    let offered = vec![new, "LFO".to_owned()];
    assert_eq!(lists(app, &controls[1]), [("Modulate with", offered)]);
    choose(app, &controls[1], "Modulate with", "LFO");
    let (_, device) = app.project().device(lfo).unwrap();
    assert_eq!(
        targets(device.kind.modulation()),
        [&controls[0], &controls[1]]
    );
    assert!(app.overlay.is_none());
}

#[test]
fn a_new_lfo_lands_straight_after_the_controls_device() {
    let (mut app, surface, controls) = surface_with(1);
    let track = controls[0].parameter.track;
    let after = ProjectEdit::AddDevice {
        track,
        kind: NewDevice::Monitor,
        at: None,
    };
    app.engine.execute(Command::Edit(after)).unwrap();
    choose(&mut app, &controls[0], "Modulate with", "New LFO");
    let chain = &app.project().track(track).unwrap().devices;
    assert_eq!(chain.len(), 3);
    assert_eq!(chain[0].id, surface);
    assert_eq!(targets(chain[1].kind.modulation()), [&controls[0]]);
}

#[test]
fn a_modulator_on_another_track_says_which() {
    let (mut app, _, controls) = surface_with(1);
    let other = another_track(&mut app);
    let add = ProjectEdit::AddDevice {
        track: other,
        kind: NewDevice::Lfo,
        at: None,
    };
    app.engine.execute(Command::Edit(add)).unwrap();
    let (_, rows) = lists(&app, &controls[0]).remove(0);
    assert_eq!(rows, ["New LFO".to_owned(), "Other \u{b7} LFO".into()]);
}

#[test]
fn a_pad_offers_x_and_y_apart() {
    let (mut app, surface, controls) = surface_with_numbers(2);
    let joint = DefinitionEdit::SetFieldJoint {
        entry: EntryKey(controls[0].parameter.key.0.clone()),
        field: controls[0].field.clone(),
        joint: Some(JointControl::new(JointKind::Xy, 2)),
    };
    define(&mut app, surface, joint);
    choose(&mut app, &controls[0], "Modulate Y with", "New LFO");
    let new = || "New LFO".to_owned();
    assert_eq!(
        lists(&app, &controls[0]),
        [
            (
                "Y is moved by",
                vec!["Go to LFO".to_owned(), "Remove from LFO".into()]
            ),
            ("Modulate X with", vec![new(), "LFO".to_owned()]),
            ("Modulate Y with", vec![new()]),
        ]
    );
    let (_, lfo) = app.project().modulators().next().unwrap();
    assert_eq!(targets(lfo.kind.modulation()), [&controls[1]]);
}

/// New LFO is used most and comes first, then the modulators of the control's own track, wherever that is in the set.
#[test]
fn a_new_lfo_is_offered_first_and_then_those_of_the_controls_track() {
    let mut rig = crate::sidebar::modulation::tests::rig();
    for track in [rig.lights, rig.lamps, rig.lights] {
        rig.lfo(track, &[]);
    }
    let lamp = rig.target("Lamp 3");
    let project = rig.window.app.project();
    let first = project.clip_tracks().next().unwrap().id;
    assert_ne!(
        first, lamp.parameter.track,
        "the lamps' track is not the first"
    );
    let (_, rows) = lists(&rig.window.app, &lamp).remove(0);
    let wanted = ["New LFO", "LFO", "Lights \u{b7} LFO", "Lights \u{b7} LFO 2"];
    assert_eq!(rows, wanted);
}

/// What the menu has about modulation is one block, after all its other rows.
#[test]
fn modulation_is_one_block_at_the_menus_end() {
    let Moved {
        window, controls, ..
    } = moved(2, 1);
    let entries = current_entries(&window.app, menu_of(&window.app, &controls[0]));
    let rule = entries
        .iter()
        .rposition(|entry| matches!(entry, Entry::Separator));
    let label = |entry: &Entry| match entry {
        Entry::Command { label, .. } | Entry::Heading(label) => (*label).to_owned(),
        Entry::Choice { label, .. } => label.clone(),
        _ => String::new(),
    };
    let (others, block) = entries.split_at(rule.unwrap() + 1);
    let block: Vec<_> = block.iter().map(label).collect();
    assert_eq!(
        block,
        [
            "Show in Mod",
            "Go to LFO",
            "Remove from LFO",
            "Modulate with",
            "New LFO"
        ]
    );
    assert_eq!(label(&others[0]), "Re-Enable Automation");
    assert!(!others.iter().any(|entry| label(entry).contains("LFO")));
}

/// Go to and Remove from, for each modulator that moves the control, and the message of each.
fn moved_by(app: &App, target: &FieldRef) -> Vec<(String, crate::messages::Message)> {
    let rows = current_entries(app, menu_of(app, target)).into_iter();
    rows.filter_map(|entry| match entry {
        Entry::Choice {
            label,
            message,
            info: Id::GoToModulator | Id::RemoveFromModulator,
        } => Some((label, message)),
        _ => None,
    })
    .collect()
}

#[test]
fn a_moved_control_goes_to_each_lfo_and_lets_go_of_it() {
    let Moved {
        mut window,
        lfo,
        controls,
        track,
        ..
    } = moved(2, 1);
    let app = &mut window.app;
    let other = another_track(app);
    for (track, kind) in [(other, NewDevice::Monitor), (other, NewDevice::Lfo)] {
        let add = ProjectEdit::AddDevice {
            track,
            kind,
            at: None,
        };
        app.engine.execute(Command::Edit(add)).unwrap();
    }
    let far = app.project().track(other).unwrap().devices[1].id;
    choose(app, &controls[0], "Modulate with", "Other \u{b7} LFO");
    let labels = |app: &App, target| -> Vec<_> {
        let rows = moved_by(app, target).into_iter();
        rows.map(|(label, _)| label).collect()
    };
    assert_eq!(
        labels(app, &controls[0]),
        [
            "Go to LFO",
            "Remove from LFO",
            "Go to Other \u{b7} LFO",
            "Remove from Other \u{b7} LFO"
        ]
    );
    assert_eq!(
        labels(app, &controls[1]),
        [""; 0],
        "nothing moves the second"
    );
    let choose = |app: &mut App, row: usize| {
        let (_, message) = moved_by(app, &controls[0]).swap_remove(row);
        let _ = crate::update::update(app, message);
    };

    let revision = app.engine.project_revision();
    choose(app, 2);
    assert_eq!(app.selection.devices, [far]);
    assert_eq!(app.selection.tracks, [other]);
    choose(app, 0);
    assert_eq!(app.selection.devices, [lfo]);
    assert_eq!(app.selection.tracks, [track]);
    assert_eq!(app.engine.project_revision(), revision, "no edit");

    // Off, the LFO still holds the control and still lets go of it, as one step.
    let off = ProjectEdit::SetDevicesActive {
        devices: vec![far],
        active: false,
    };
    app.engine.execute(Command::Edit(off)).unwrap();
    choose(app, 3);
    let held = |app: &App, id| {
        let (_, device) = app.project().device(id).unwrap();
        device.kind.modulation().len()
    };
    assert_eq!((held(app, lfo), held(app, far)), (1, 0));
    app.engine.execute(Command::Undo).unwrap();
    assert_eq!((held(app, lfo), held(app, far)), (1, 1));
}

#[test]
fn a_modulators_own_number_offers_none() {
    let Moved {
        window, lfo, track, ..
    } = moved(1, 1);
    let phase = phase(track, lfo);
    assert_eq!(lists(&window.app, &phase), []);
}

/// How far the open menu is scrolled, and where it shows.
#[derive(Default)]
struct Offset(Option<(f32, Rectangle)>);
impl Operation for Offset {
    fn traverse(&mut self, children: &mut dyn FnMut(&mut dyn Operation)) {
        children(self);
    }
    fn scrollable(
        &mut self,
        id: Option<&iced::widget::Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn operation::Scrollable,
    ) {
        if id == Some(&iced::widget::Id::new(crate::context_menu::SCROLL)) {
            self.0 = Some((translation.y, bounds));
        }
    }
}

/// With more modulators than the window is high, the menu stays inside it, scrolls, and the keyboard brings its
/// row into view.
#[test]
fn a_long_menu_scrolls_inside_the_window() {
    let (mut app, _, controls) = surface_with(1);
    let track = controls[0].parameter.track;
    for _ in 0..60 {
        let add = ProjectEdit::AddDevice {
            track,
            kind: NewDevice::Lfo,
            at: None,
        };
        app.engine.execute(Command::Edit(add)).unwrap();
    }
    let target = menu_of(&app, &controls[0]);
    let at = Point::new(300.0, 500.0);
    app.open_overlay(crate::overlay::Overlay::Context(OpenMenu { at, target }));
    let mut window = Window::new(app).sized(Size::new(1200.0, 700.0));
    window.key(Key::Named(Named::ArrowUp));
    let last = window.app.menu_highlight;
    assert!(last.is_some_and(|row| row >= 60), "{last:?}");
    let mut offset = Offset::default();
    window.operate(&mut offset);
    let (scrolled, shown) = offset.0.expect("a long menu scrolls");
    assert!(
        shown.y >= 0.0 && shown.y + shown.height <= 700.0,
        "{shown:?}"
    );
    assert!(scrolled > 0.0, "the last row came into view");
    window.key(Key::Named(Named::Enter));
    // The last row of all is the last LFO.
    let (_, last) = window.app.project().modulators().last().unwrap();
    assert_eq!(targets(last.kind.modulation()), [&controls[0]]);
}
