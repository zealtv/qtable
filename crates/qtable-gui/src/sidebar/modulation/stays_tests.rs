//! The Mod tab keeps its modulator while the set is played and other things are selected, so that a Command-click adds
//! to it each time. Each state here is one in which the LFO still looked selected and a Command-click did nothing.
use super::tests::{Rig, command, rig};
use super::*;
use crate::detail_switch::{View, toggle};
use crate::drafts::LfoField;
use crate::grid::Action as Grid;
use crate::messages::EditMessage;
use iced::keyboard::key::Named;
use qtable_engine::engine::Command;

/// A set with a clip in the first slot of Lights, and an LFO there that moves Dimmer, which was clicked on its title.
fn on_an_lfo() -> (Rig, DeviceId) {
    let mut rig = rig();
    let track = rig.lights;
    rig.send(Message::Grid(Grid::Select(track, 0)));
    rig.send(Message::Edit(EditMessage::CreateSelectedClip));
    let lfo = rig.lfo(track, &["Dimmer"]);
    rig.select_track(track);
    rig.select_device(lfo);
    assert_eq!(rig.title(), "LFO moves");
    (rig, lfo)
}

/// That a Command-click on `name` adds it to what the LFO moves, and nothing else.
fn adds(rig: &mut Rig, name: &str, state: &str) {
    let before = rig.moved();
    assert_eq!(rig.title(), "LFO moves", "{state}");
    command(rig, true);
    rig.press(name);
    command(rig, false);
    assert_eq!(rig.moved().last().unwrap(), name, "{state}");
    assert_eq!(rig.moved().len(), before.len() + 1, "{state}");
    assert_eq!(rig.title(), "LFO moves", "{state}: and again");
}

/// What the grid does with the keys, by name.
fn in_the_grid(rig: &mut Rig) -> Vec<(&'static str, Grid)> {
    let (lights, lamps) = (rig.lights, rig.lamps);
    let scene = rig.app().project().scenes[0].id;
    let ground = crate::selection::ColumnOwner::Track(lights);
    vec![
        ("a clip fired", Grid::LaunchClip(lights, 0)),
        ("a clip", Grid::Select(lights, 0)),
        ("an empty slot", Grid::Select(lamps, 1)),
        ("a scene", Grid::SelectScene(scene)),
        ("a scene fired", Grid::LaunchScene(scene)),
        ("the track's header", Grid::SelectTrack(lights, false)),
        ("another track's", Grid::SelectTrack(lamps, false)),
        ("the ground", Grid::SelectBlankColumn(ground)),
        ("stop", Grid::StopTrack(lights)),
    ]
}

/// Each of them, then back to Device View by the track's header or by the switch.
#[test]
fn what_the_grid_does_leaves_it_on_its_lfo() {
    let (mut first, _) = on_an_lfo();
    for (state, action) in in_the_grid(&mut first) {
        for by_header in [true, false] {
            let (mut rig, _) = on_an_lfo();
            rig.send(Message::Grid(action.clone()));
            assert_eq!(rig.app().focus, Focus::Grid, "{state}");
            if by_header {
                let lights = rig.lights;
                rig.select_track(lights);
                adds(&mut rig, "Haze", state);
            } else {
                rig.send(Message::ShowDetailView(View::Devices));
                let here = crate::device_chain::shown_track(rig.app()) == Some(rig.lights);
                let name = if here { "Haze" } else { "Lamp 3" };
                if crate::device_chain::shown_track(rig.app()) != Some(rig.app().project().main.id)
                {
                    adds(&mut rig, name, state);
                }
            }
        }
    }
}

/// A window with room for both views.
const TALL: iced::Size = iced::Size::new(2000.0, 1300.0);

/// With Device View under Clip View nothing brings the keys back to it but a click there.
#[test]
fn with_both_views_open_it_stays_wherever_the_keys_go() {
    let (mut first, _) = on_an_lfo();
    let mut in_view = 0;
    for (state, action) in in_the_grid(&mut first) {
        let (mut rig, _) = on_an_lfo();
        rig.window.resize(TALL);
        rig.send(Message::WindowResized(TALL));
        toggle(rig.app(), View::Clip);
        rig.send(Message::Grid(action));
        let track = rig.lights;
        if crate::device_chain::shown_track(rig.app()) == Some(track) {
            adds(&mut rig, "Haze", state);
            in_view += 1;
        }
    }
    assert!(in_view >= 5, "{in_view}");
    let (mut rig, lfo) = on_an_lfo();
    rig.window.resize(TALL);
    rig.send(Message::WindowResized(TALL));
    toggle(rig.app(), View::Clip);
    let lights = rig.lights;
    rig.send(Message::Grid(Grid::Select(lights, 0)));
    crate::detail_switch::focus(rig.app(), View::Clip);
    rig.send(Message::Tick);
    adds(&mut rig, "Haze", "the keys in Clip View");
    crate::detail_switch::focus(rig.app(), View::Clip);
    rig.send(Message::Tick);
    rig.show();
    rig.click("LFO | Lights \u{b7} Dimmer");
    assert_eq!(rig.selected(), Some(Key::Join(lfo, 1)));
    adds(&mut rig, "Density", "the keys in the column after that");
}

#[test]
fn a_control_that_is_played_leaves_it_and_shows_its_own_row() {
    let (mut rig, lfo) = on_an_lfo();
    rig.press("Haze");
    assert_eq!(rig.title(), "LFO moves");
    assert_eq!(rig.selected(), None);
    assert!(rig.list().contains(&"- Last touched".to_owned()));
    rig.press("Dimmer");
    assert_eq!(
        rig.selected(),
        Some(Key::Join(lfo, 1)),
        "its Depth is at hand"
    );
    adds(&mut rig, "Haze", "after a control was played");
    let lamps = rig.lamps;
    rig.select_track(lamps);
    rig.press("Lamp 1");
    adds(&mut rig, "Lamp 3", "on another track");
}

#[test]
fn another_device_selected_with_it_leaves_it() {
    let (mut rig, lfo) = on_an_lfo();
    let lights = rig.lights;
    let fog = rig.app().project().track(lights).unwrap().devices[1].id;
    rig.app().selection.command_down = true;
    rig.select_device(fog);
    rig.app().selection.command_down = false;
    assert_eq!(rig.app().selection.devices, [lfo, fog]);
    adds(&mut rig, "Haze", "two selected");
    // The same by selecting the LFO last.
    rig.select_device(fog);
    assert_eq!(rig.title(), "Every modulation");
    rig.app().selection.command_down = true;
    rig.select_device(lfo);
    rig.app().selection.command_down = false;
    assert_eq!(rig.app().selection.devices, [fog, lfo]);
    adds(&mut rig, "Density", "two selected, the LFO last");
}

#[test]
fn the_ground_of_another_device_leaves_it_and_its_title_ends_it() {
    let (mut rig, _) = on_an_lfo();
    let lights = rig.lights;
    let fog = rig.app().project().track(lights).unwrap().devices[1].id;
    let ground = crate::device_chain::Action::Select(fog);
    rig.send(Message::Device(ground));
    assert_eq!(rig.app().selection.devices, [fog]);
    adds(&mut rig, "Haze", "the ground of Fog");
    rig.select_device(fog);
    assert_eq!(rig.title(), "Every modulation");
}

#[test]
fn what_ends_it() {
    // Another LFO, by its title and by its ground.
    for by_title in [true, false] {
        let (mut rig, _) = on_an_lfo();
        let other = rig.lfo(rig.lights, &["Haze"]);
        if by_title {
            rig.select_device(other);
        } else {
            rig.send(Message::Device(crate::device_chain::Action::Select(other)));
        }
        assert_eq!(shown_modulator(rig.app()), Some(other));
    }
    // Go to LFO, in the menu of a control that another moves.
    let (mut rig, lfo) = on_an_lfo();
    let other = rig.lfo(rig.lamps, &["Haze"]);
    let go = crate::device_chain::modulate::Action::Go(other);
    rig.send(Message::Device(crate::device_chain::Action::Modulate(go)));
    assert_eq!(shown_modulator(rig.app()), Some(other));
    // A click on a mark, and Show in Mod.
    for by_mark in [true, false] {
        let lights = rig.lights;
        rig.select_track(lights);
        rig.select_device(lfo);
        if by_mark {
            let place = crate::control::corner::Place::default();
            let at = place.hit(rig.shown("Dimmer")).center();
            rig.window.rest();
            rig.window.click(at);
        } else {
            rig.menu("Dimmer", "Show in Mod");
        }
        assert_eq!(rig.title(), "Dimmer is moved by", "{by_mark}");
        // A control goes with the selection, and the LFO doesn't come back by itself.
        rig.send(Message::Grid(Grid::Select(lights, 0)));
        assert_eq!(rig.title(), "Every modulation", "{by_mark}");
    }
    // The × on the title, held or not. It stays gone while the LFO is still selected.
    for held in [false, true] {
        let lights = rig.lights;
        rig.select_track(lights);
        rig.select_device(lfo);
        if held {
            rig.click_in_tab("hold");
        }
        rig.click_in_tab("let-go");
        assert_eq!(rig.title(), "Every modulation", "{held}");
        rig.send(Message::Tick);
        assert_eq!(rig.app().selection.devices, [lfo]);
        assert_eq!(rig.title(), "Every modulation", "{held}");
        rig.click_in_tab("let-go");
        assert_eq!(rig.title(), "Every modulation", "nothing to let go of");
    }
    // The LFO's own deletion.
    rig.select_device(lfo);
    let devices = vec![lfo];
    rig.edit(ProjectEdit::RemoveDevices { devices });
    rig.send(Message::Tick);
    assert_eq!(rig.title(), "Every modulation");
}

/// Away from the tab the selection moves on, and the LFO that is selected as it comes back is what it is about.
#[test]
fn it_comes_back_on_what_it_was_about_or_on_the_lfo_selected_meanwhile() {
    let (mut rig, lfo) = on_an_lfo();
    let other = rig.lfo(rig.lights, &[]);
    rig.tab(ColumnView::Browser);
    rig.press("Haze");
    rig.show();
    assert_eq!(shown_modulator(rig.app()), Some(lfo));
    rig.tab(ColumnView::Browser);
    rig.app().selection.devices = vec![other];
    rig.send(Message::Tick);
    rig.show();
    assert_eq!(shown_modulator(rig.app()), Some(other));
}

/// Two LFOs on Lights, the tab about the first.
fn on_the_first_of_two() -> (Rig, [DeviceId; 2]) {
    let (mut rig, first) = on_an_lfo();
    let lights = rig.lights;
    let second = rig.lfo(lights, &["Lamp 1"]);
    rig.select_device(first);
    assert_eq!(rig.title(), "LFO moves");
    (rig, [first, second])
}

/// A Command-click adds to the LFO that is selected: a copy just made, a pasted one, or one whose face was turned.
#[test]
fn another_lfo_that_comes_to_be_selected_takes_the_tab() {
    use crate::clip_shortcuts::Shortcut;
    use crate::device_chain::{Action as Chain, lfo_face};
    use qtable_engine::model::{LfoParameter, LfoSync};
    type Do = fn(&mut Rig, [DeviceId; 2]);
    let turned: [(&str, Do); 5] = [
        ("duplicated", |rig, [first, _]| {
            rig.send(Message::Device(Chain::MenuCommand(
                first,
                Shortcut::Duplicate,
            )));
        }),
        ("pasted", |rig, [first, _]| {
            rig.send(Message::Device(Chain::MenuCommand(first, Shortcut::Copy)));
            rig.send(Message::Device(Chain::MenuCommand(first, Shortcut::Paste)));
        }),
        ("its Wave", |rig, [_, second]| {
            let wave = LfoField::Parameter(LfoParameter::Wave);
            rig.send(Message::Device(Chain::Lfo(lfo_face::Action::Set(
                second, wave, 1.0,
            ))));
        }),
        ("its Rate", |rig, [_, second]| {
            let rate = LfoField::Parameter(LfoParameter::Rate);
            rig.send(Message::Device(Chain::Lfo(lfo_face::Action::Set(
                second, rate, 2.0,
            ))));
        }),
        ("its Sync", |rig, [_, second]| {
            let sync = lfo_face::Action::Sync(second, LfoSync::Set);
            rig.send(Message::Device(Chain::Lfo(sync)));
        }),
    ];
    for (what, act) in turned {
        for held in [false, true] {
            let (mut rig, lfos) = on_the_first_of_two();
            if held {
                rig.click_in_tab("hold");
            }
            act(&mut rig, lfos);
            let [selected] = rig.app().selection.devices[..] else {
                panic!("{what}: one is selected");
            };
            assert_ne!(selected, lfos[0], "{what}");
            let about = if held { lfos[0] } else { selected };
            assert_eq!(
                shown_modulator(rig.app()),
                Some(about),
                "{what}, Hold {held}"
            );
            command(&mut rig, true);
            rig.press("Haze");
            command(&mut rig, false);
            let haze = rig.target("Haze");
            let moves = lines::rows(rig.app().project(), about);
            assert!(
                moves.iter().any(|row| row.target == haze),
                "{what}, Hold {held}"
            );
        }
    }
}

/// The LFO in the tab goes with Delete, comes with Undo and goes with Redo, and a Command-click never reaches one that
/// isn't there.
#[test]
fn an_lfo_deleted_undone_and_redone_leaves_the_tab_with_what_there_is() {
    let (mut rig, lfo) = on_an_lfo();
    rig.key(Named::Delete);
    let gone = |rig: &mut Rig, state: &str| {
        assert!(rig.app().project().device(lfo).is_none(), "{state}");
        assert_eq!(rig.title(), "Every modulation", "{state}");
        assert_eq!(rig.selected(), None, "{state}");
        let revision = rig.app().project_revision();
        command(rig, true);
        rig.press("Haze");
        command(rig, false);
        assert_eq!(rig.app().project_revision(), revision, "{state}");
        let says = "Select an LFO, then \u{2318}-click a control to add it.";
        assert_eq!(rig.app().status.message(), Some(says), "{state}");
    };
    gone(&mut rig, "deleted");
    rig.window.undo();
    rig.send(Message::Tick);
    assert_eq!(rig.moved(), ["Dimmer"]);
    rig.select_device(lfo);
    adds(&mut rig, "Haze", "undone");
    rig.window.undo();
    rig.send(Message::Tick);
    assert_eq!(rig.moved(), ["Dimmer"]);
    assert_eq!(rig.title(), "LFO moves", "the join undone, the LFO stays");
    // Deleted again and undone, Redo takes it away under the tab.
    rig.select_device(lfo);
    rig.key(Named::Delete);
    rig.window.undo();
    rig.select_device(lfo);
    assert_eq!(rig.title(), "LFO moves");
    rig.app().engine.execute(Command::Redo).unwrap();
    rig.send(Message::Tick);
    gone(&mut rig, "redone");
}

/// Another set may have a device of the same id: the tab begins it anew.
#[test]
fn another_set_opened_lets_go_of_the_lfo() {
    let (mut rig, lfo) = on_an_lfo();
    rig.click("LFO | Lights \u{b7} Dimmer");
    rig.click_in_tab("hold");
    let same = Box::new(rig.app().project().clone());
    let set = Ok((std::path::PathBuf::from("other.qtable"), same));
    assert!(crate::files::open_set(rig.app(), set));
    rig.send(Message::Tick);
    assert!(rig.app().project().device(lfo).is_some());
    assert_eq!(shown_modulator(rig.app()), None);
    assert_eq!(rig.title(), "Every modulation");
    assert_eq!(rig.selected(), None);
}
