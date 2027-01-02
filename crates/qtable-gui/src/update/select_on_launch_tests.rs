//! Every way of launching, with Settings' Select on Launch on and off: on, what is launched is selected, as
//! before there was a setting; off, the launch leaves the selection, the Detail View and the keys alone.
use crate::app::App;
use crate::control::map_layer::collect;
use crate::control_focus::{ControlOwner, View};
use crate::device_chain::typing_tests::Window;
use crate::drafts::ControlId;
use crate::focus::Focus;
use crate::grid::{Action, Selection};
use crate::messages::Message;
use crate::selection::{ColumnCell, ColumnOwner};
use iced::Point;
use iced::keyboard::{Key, key::Named};
use qtable_engine::engine::{Engine, Snapshot};
use qtable_engine::model::*;
use qtable_remote::{Endpoint, Input};
use std::time::{Duration, Instant};

const ONE: TrackId = TrackId(1);
const TWO: TrackId = TrackId(2);
const GROUP: TrackId = TrackId(3);

/// A control of the Detail View, selected before each launch.
fn detail_control() -> ControlId {
    ControlId::action(View::Clip, "before-the-launch", ControlOwner::Song)
}

fn slot(track: TrackId, scene: u64) -> ControlRef {
    ControlRef::ClipSlot {
        track,
        scene: SceneId(scene),
    }
}

/// What the mappings drive: note 60 and key `a` the first, and so on.
fn mapped() -> [ControlRef; 5] {
    [
        slot(ONE, 1),
        slot(GROUP, 1),
        ControlRef::Scene(SceneId(1)),
        slot(ONE, 3),
        ControlRef::SceneNavigation(SceneNavigation::Launch),
    ]
}

/// Tracks One (in a group) and Two, with clips in the first two of three scenes and the clip Two holds in the
/// second selected. The Detail View has the keys, its clip's timeline and one of its controls with them.
fn app(select_on_launch: bool) -> App {
    let mut project = Project {
        tracks: vec![Track::new(ONE, "One", 3), Track::new(TWO, "Two", 3)],
        scenes: (1..=3).map(|id| Scene::new(SceneId(id), "")).collect(),
        global_quantisation: GlobalQuantisation::None,
        ..Project::default()
    };
    for (at, track) in project.tracks.iter_mut().enumerate() {
        for row in 0..2 {
            let id = ClipId((at * 10 + row + 1) as u64);
            let clip = Clip::new(id, "Clip", BeatTime(3840), track.colour).unwrap();
            track.slots[row].clip = Some(clip);
        }
    }
    project.insert_group(Track::new_group(GROUP, "Group", 3), &[ONE]);
    for (at, control) in mapped().into_iter().enumerate() {
        let note = Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Note(60 + at as u8),
        });
        let key = Source::Key(KeySource {
            key: KeyName(letter(at)),
        });
        for source in [note, key] {
            let id = MappingId(project.mappings.len() as u64 + 1);
            let row = RemoteMapping::new(id, source, control.clone(), 0.0, 1.0);
            project.mappings.push(row);
        }
    }
    project.validate().unwrap();
    let mut app = App::new(Engine::new(project).unwrap(), "120".into(), None);
    // No settings file here, so the choice holds for the session only and the save says so.
    let _ = app.remote.set_select_on_launch(select_on_launch);
    let _ = crate::update::update(&mut app, Message::Grid(Action::Select(TWO, 1)));
    app.chrome.detail_open = true;
    app.focus = Focus::Detail;
    app.chrome.focus_view = crate::detail_switch::View::Clip;
    app.control_focus.claim(detail_control());
    app.clip_view.editor.focused = true;
    app
}

fn letter(at: usize) -> String {
    ((b'a' + at as u8) as char).to_string()
}

/// The selection, what the Detail View shows, and what has the keys.
fn state(app: &App) -> impl PartialEq + std::fmt::Debug + use<> {
    let selection = &app.selection;
    (
        (selection.clip, selection.scene, selection.cell),
        (selection.owner, selection.tracks.clone()),
        (selection.inspector_tab, app.chrome.detail_open),
        crate::detail_switch::shown_clip(app),
        (app.focus, app.chrome.focus_view),
        (app.control_focus.current(), app.clip_view.editor.focused),
    )
}

/// Waits until the engine says the launch has happened.
fn wait(app: &App, launched: impl Fn(&Snapshot) -> bool) {
    let until = Instant::now() + Duration::from_secs(2);
    while !launched(&app.engine.snapshot()) {
        assert!(Instant::now() < until, "nothing launched");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn plays(snapshot: &Snapshot, track: TrackId) -> bool {
    let mut tracks = snapshot.tracks.iter();
    tracks.any(|at| at.id == track && at.playing_slot == Some(0))
}

/// The middle of the launch square at the left of what `control` names in the grid.
fn square(window: &mut Window, control: &ControlRef) -> Point {
    let found = collect(|operation| window.operate(operation));
    let (area, _) = found.iter().find(|(_, of)| of == control).unwrap();
    Point::new(area.x + area.height / 2.0, area.center_y())
}

fn group_cell(row: usize) -> Option<ColumnCell> {
    Some(ColumnCell {
        owner: ColumnOwner::Group(GROUP),
        row,
        active: true,
    })
}

const CLIP_ONE: Option<Selection> = Some(Selection {
    track: ONE,
    slot: 0,
});

/// A clip, a group's slot and a scene by their squares in the whole window, where the press also reaches the pane
/// round the grid and the canvas's own focus.
#[test]
fn a_click_on_a_launch_square_selects_and_takes_the_keys_only_while_the_setting_is_on() {
    for on in [true, false] {
        for control in &mapped()[..3] {
            let mut window = Window::new(app(on));
            let at = square(&mut window, control);
            let before = state(&window.app);
            window.click(at);
            let app = &window.app;
            match control {
                ControlRef::Scene(id) => wait(app, |now| now.last_triggered_scene == Some(*id)),
                _ => wait(app, |now| plays(now, ONE)),
            }
            if !on {
                assert_eq!(state(app), before, "{control:?}");
                continue;
            }
            assert_eq!(app.focus, Focus::Grid, "{control:?}");
            assert_ne!(app.control_focus.current(), Some(detail_control()));
            assert!(!app.clip_view.editor.focused);
            match control {
                ControlRef::Scene(id) => assert_eq!(app.selection.scene, Some(*id)),
                ControlRef::ClipSlot { track: ONE, .. } => {
                    assert_eq!(app.selection.clip, CLIP_ONE)
                }
                _ => assert_eq!(app.selection.cell, group_cell(0)),
            }
        }
    }
}

/// An empty slot's stop square never selected; with the setting off it leaves the keys too.
#[test]
fn a_click_on_an_empty_slots_stop_square_follows_the_setting_for_the_keys() {
    for on in [true, false] {
        let mut window = Window::new(app(on));
        let at = square(&mut window, &slot(ONE, 3));
        let before = state(&window.app);
        window.click(at);
        assert_eq!(window.app.selection.clip.unwrap().track, TWO);
        assert_eq!(state(&window.app) == before, !on);
    }
}

/// Only the launch squares leave the keys alone: a click on a clip's name still selects it.
#[test]
fn a_click_on_a_clips_name_selects_it_with_the_setting_off() {
    let mut window = Window::new(app(false));
    let mut at = square(&mut window, &slot(ONE, 1));
    at.x += 40.0;
    window.click(at);
    assert_eq!(window.app.selection.clip, CLIP_ONE);
    assert_eq!(window.app.focus, Focus::Grid);
}

fn press(app: &mut App, at: usize, key: bool) {
    let inputs = if key {
        [true, false].map(|pressed| Input::Key {
            key: letter(at),
            pressed,
            repeat: false,
        })
    } else {
        [0x90, 0x80].map(|status| Input::Midi(vec![status, 60 + at as u8, 100].into()))
    };
    for input in inputs {
        app.remote.ingress.push(Endpoint::Keyboard, input);
    }
    let _ = crate::update::update(app, Message::Remote(crate::remote::Action::Wake));
}

#[test]
fn a_mapped_slot_selects_only_while_the_setting_is_on_by_midi_and_by_key() {
    for key in [false, true] {
        for on in [true, false] {
            for (at, control) in mapped().iter().enumerate().take(4) {
                let mut app = app(on);
                let before = state(&app);
                press(&mut app, at, key);
                match control {
                    ControlRef::Scene(id) => {
                        wait(&app, |now| now.last_triggered_scene == Some(*id))
                    }
                    ControlRef::ClipSlot {
                        scene: SceneId(1), ..
                    } => wait(&app, |now| plays(now, ONE)),
                    _ => {}
                }
                // A mapped scene selects nothing either way, as before there was a setting.
                if !on || matches!(control, ControlRef::Scene(_)) {
                    assert_eq!(state(&app), before, "{control:?} key {key} on {on}");
                    continue;
                }
                match at {
                    0 => assert_eq!(app.selection.clip, CLIP_ONE),
                    1 => assert_eq!(app.selection.cell, group_cell(0)),
                    _ => assert_eq!(app.selection.clip.unwrap().slot, 2),
                }
            }
        }
    }
}

/// Live keeps this apart from Select on Launch: one button plays the set from top to bottom.
#[test]
fn the_mapped_launch_of_the_selected_scene_moves_on_whatever_the_setting() {
    for key in [false, true] {
        for on in [true, false] {
            let mut app = app(on);
            let select = Action::SelectScene(SceneId(1));
            let _ = crate::update::update(&mut app, Message::Grid(select));
            for (launched, next) in [(1, 2), (2, 3), (3, 3)] {
                press(&mut app, 4, key);
                wait(&app, |now| {
                    now.last_triggered_scene == Some(SceneId(launched))
                });
                let selected = app.selection.scene;
                assert_eq!(selected, Some(SceneId(next)), "key {key} on {on}");
            }
        }
    }
}

/// Return launches what is selected, so the selection stays either way; off, the selected control does too.
#[test]
fn return_launches_the_selection_and_leaves_the_selected_control_with_the_setting_off() {
    let group = Action::SelectColumn(ColumnOwner::Group(GROUP), Some(0));
    for on in [true, false] {
        for select in [
            Action::Select(ONE, 0),
            group.clone(),
            Action::SelectScene(SceneId(1)),
        ] {
            let mut app = app(on);
            let _ = crate::update::update(&mut app, Message::Grid(select.clone()));
            app.control_focus.claim(detail_control());
            let before = state(&app);
            let mut window = Window::new(app);
            window.key(Key::Named(Named::Enter));
            wait(&window.app, |now| plays(now, ONE));
            assert_eq!(state(&window.app) == before, !on, "{select:?}");
            window.app.control_focus.claim(detail_control());
            assert_eq!(state(&window.app), before, "only the control: {select:?}");
        }
    }
}

/// A click on a launch square calls off a move that waits for its destination, whatever the setting. With it off a
/// pad or a key, which is no click, leaves the move waiting.
#[test]
fn a_launch_never_moves_a_clip_that_waits_for_its_destination() {
    for on in [true, false] {
        for by_click in [true, false] {
            let mut app = app(on);
            let set = app.project().clone();
            app.selection.move_clip = true;
            if by_click {
                let _ = crate::update::update(&mut app, Message::Grid(Action::LaunchClip(ONE, 0)));
            } else {
                press(&mut app, 0, false);
            }
            wait(&app, |now| plays(now, ONE));
            assert_eq!(app.project(), &set);
            assert_eq!(app.selection.move_clip, !on && !by_click);
        }
    }
}
