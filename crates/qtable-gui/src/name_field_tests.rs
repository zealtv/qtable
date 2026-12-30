//! A name typed fast, through the whole window: its last letters and Return in one frame, before the app has
//! drawn the letters.
use crate::app::App;
use crate::completion::tests::desk;
use crate::control_focus::View;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ControlId, DraftKey, OutputField, SceneField, TrackField};
use crate::focus::Focus;
use crate::grid::Action;
use crate::messages::{EditMessage, Message};
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::model::{Track, TrackId};

const TRACK: TrackId = TrackId(1);

type Open = fn(&mut Window);
type Name = fn(&App) -> &str;

fn send(window: &mut Window, message: Message) {
    let task = crate::update::update(&mut window.app, message);
    window.task(task);
}

/// The keyboard in `field` of `view`.
fn press(window: &mut Window, view: View, field: DraftKey) {
    let field = window.bounds(ControlId::field(view, field));
    window.click(field.center());
}

fn track_name(app: &App) -> &str {
    &app.project().track(TRACK).unwrap().name
}

fn scene_name(app: &App) -> &str {
    &app.project().scenes[0].name
}

fn clip_name(app: &App) -> &str {
    &app.project().clip(TRACK, 0).unwrap().name
}

/// Every name field that isn't a clip's own in the grid, how it opens, and the name it sets.
const FIELDS: [(&str, Open, Name); 4] = [
    (
        "a track's title",
        |window| {
            let rename = EditMessage::BeginRenameHeader(TRACK);
            send(window, Message::Edit(rename));
        },
        track_name,
    ),
    (
        "a scene in the grid",
        |window| {
            let rename = EditMessage::BeginRenameScene(window.app.project().scenes[0].id);
            send(window, Message::Edit(rename));
        },
        scene_name,
    ),
    (
        "the scene's settings",
        |window| {
            let scene = window.app.project().scenes[0].id;
            send(window, Message::Grid(Action::SelectScene(scene)));
            press(
                window,
                View::Scene,
                DraftKey::scene(scene, SceneField::Name),
            );
        },
        scene_name,
    ),
    (
        "the clip's settings",
        |window| {
            send(window, Message::Grid(Action::OpenClip(TRACK, 0)));
            press(window, View::Clip, crate::view::clip_name_key(TRACK, 0));
        },
        clip_name,
    ),
];

#[test]
fn a_name_and_return_in_one_frame_keep_every_letter() {
    let mut wrong = vec![];
    for (field, open, name) in FIELDS {
        let plain = |key| (key, Modifiers::NONE);
        let letter = |c: char| plain(Key::Character(c.to_string().into()));
        let mut keys: Vec<_> = "Chorus".chars().map(letter).collect();
        keys.push(plain(Key::Named(Named::Enter)));
        // A key a frame, the last letter with Return, and all in one.
        let named = [1, 2, keys.len()].map(|together| {
            let mut window = Window::new(desk(|_| {}));
            open(&mut window);
            let (slow, fast) = keys.split_at(keys.len() - together);
            for key in slow {
                window.at_once([key.clone()]);
            }
            window.at_once(fast.iter().cloned());
            name(&window.app).to_owned()
        });
        assert!(named[0].ends_with("Chorus"), "{field}: {named:?}");
        if named[1..] != [named[0].clone(), named[0].clone()] {
            wrong.push(format!("{field}: {named:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What Command-R names on the grid, how it is selected, and a key of the grid that adds one more.
type Count = fn(&App) -> usize;
const NAMED: [(&str, Open, (&str, Count)); 4] = [
    (
        "a clip",
        |window| send(window, Message::Grid(Action::Select(TRACK, 0))),
        ("d", clips),
    ),
    (
        "several clips",
        |window| {
            send(window, Message::Grid(Action::Select(TRACK, 0)));
            window.chord(Key::Character("d".into()), Modifiers::COMMAND);
            send(window, Message::Grid(Action::Select(TRACK, 0)));
            window.chord(Key::Named(Named::ArrowDown), Modifiers::SHIFT);
        },
        ("d", clips),
    ),
    (
        "a title",
        |window| send(window, Message::Grid(Action::SelectTrack(TRACK, false))),
        ("d", |app| app.project().tracks.len()),
    ),
    (
        "a scene",
        |window| {
            let scene = window.app.project().scenes[0].id;
            send(window, Message::Grid(Action::SelectScene(scene)));
        },
        ("i", |app| app.project().scenes.len()),
    ),
];

fn clips(app: &App) -> usize {
    let slots = &app.project().track(TRACK).unwrap().slots;
    slots.iter().filter(|slot| slot.clip.is_some()).count()
}

/// Opens the name of what is selected, by Command-R or by Rename in its menu.
fn rename(window: &mut Window, by_menu: bool) {
    if by_menu {
        let selection = &window.app.selection;
        let menu = match (selection.clip, selection.scene) {
            (Some(at), _) => Action::ContextMenu(at.track, at.slot),
            (None, Some(scene)) => Action::SceneMenu(scene),
            (None, None) => Action::HeaderMenu(TRACK),
        };
        send(window, Message::Grid(menu));
        choose(window, "Rename");
    } else {
        window.chord(Key::Character("r".into()), Modifiers::COMMAND);
    }
    assert!(crate::typing::naming(&window.app), "a name is open");
}

/// Chooses `label` in the open menu, by the keyboard.
fn choose(window: &mut Window, label: &str) {
    use crate::context_menu::{Entry, current_entries};
    let target = window.app.menu_target().expect("a menu is open");
    let row = (current_entries(&window.app, target).into_iter())
        .filter_map(|entry| match entry {
            Entry::Command {
                label,
                enabled: true,
                ..
            } => Some(label),
            _ => None,
        })
        .position(|row| row == label)
        .expect(label);
    for _ in 0..=row {
        window.key(Key::Named(Named::ArrowDown));
    }
    window.key(Key::Named(Named::Enter));
}

/// Seen in the app on 2026-12-30: Command-R, a name and Return left the keys with the Detail View, so
/// Command-D made no copy.
#[test]
fn after_a_name_typed_on_the_grid_the_keys_are_still_the_grids() {
    let mut wrong = vec![];
    for (named, select, (adds, count)) in NAMED {
        for by_menu in [false, true] {
            for end in [Named::Enter, Named::Escape] {
                let mut window = Window::new(desk(|_| {}));
                select(&mut window);
                rename(&mut window, by_menu);
                window.type_text("Chorus");
                window.key(Key::Named(end));
                assert!(!crate::typing::naming(&window.app), "{named}: {end:?}");
                let before = count(&window.app);
                window.chord(Key::Character(adds.into()), Modifiers::COMMAND);
                if window.app.focus != Focus::Grid || count(&window.app) <= before {
                    wrong.push(format!("{named}, by menu: {by_menu}, {end:?}"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A click on another slot, on the grid's empty space and in the Detail View: each ends the name, keeping it.
#[test]
fn a_click_ends_a_name_typed_on_the_grid_and_the_keys_go_where_it_lands() {
    let beside = TrackId(50);
    let two = || {
        Window::new(desk(|project| {
            let track = Track::new(beside, "Beside", project.scenes.len());
            project.tracks.push(track);
        }))
    };
    let window = two();
    let path = ControlId::field(View::Mixer, DraftKey::Track(beside, TrackField::Path));
    let column = window.bounds(path);
    let foot = window.size().height;
    let at = |x, y| iced::Point::new(x, y);
    let places = [
        ("a slot", Focus::Grid, at(column.center_x(), 75.0)),
        ("empty space", Focus::Grid, at(column.x + 600.0, 200.0)),
        ("the Detail View", Focus::Detail, at(1000.0, foot - 40.0)),
    ];
    let mut wrong = vec![];
    for (named, select, _) in NAMED {
        for (place, focus, at) in places {
            let mut window = two();
            select(&mut window);
            rename(&mut window, false);
            window.type_text("Chorus");
            window.click(at);
            let app = &window.app;
            if place == "a slot" {
                let on = app.selection.clip.map(|clip| clip.track);
                assert_eq!(on, Some(beside), "{named}: the click selects a slot");
            }
            let kept = [track_name(app), scene_name(app), clip_name(app)].contains(&"Chorus");
            let open = crate::typing::naming(app);
            if app.focus != focus || open || !kept {
                let has = app.focus;
                wrong.push(format!(
                    "{named}, {place}: {has:?}, open {open}, kept {kept}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The field lets Up and Down by, and the grid has the keys.
#[test]
fn arrows_in_a_name_typed_on_the_grid_leave_the_selection() {
    for (named, select, _) in NAMED {
        let mut window = Window::new(desk(|_| {}));
        select(&mut window);
        rename(&mut window, false);
        let of = |app: &App| (app.selection.clip, app.selection.scene, app.selection.cell);
        let before = of(&window.app);
        for text in ["", "Chorus"] {
            window.type_text(text);
            window.key(Key::Named(Named::ArrowDown));
            window.key(Key::Named(Named::ArrowUp));
            window.key(Key::Named(Named::ArrowUp));
            assert_eq!(of(&window.app), before, "{named}");
        }
        assert!(crate::typing::naming(&window.app), "{named}");
    }
}

/// A name in the Detail View is typed where the keys already are.
#[test]
fn a_name_typed_in_the_detail_view_leaves_the_keys_there() {
    for (field, open, _) in [FIELDS[2], FIELDS[3]] {
        for end in [Named::Enter, Named::Escape] {
            let mut window = Window::new(desk(|_| {}));
            open(&mut window);
            window.type_text("Chorus");
            window.key(Key::Named(end));
            assert_eq!(window.app.focus, Focus::Detail, "{field}: {end:?}");
        }
    }
}

/// A track's Path and delay stand on the grid, under its title.
#[test]
fn after_a_field_typed_on_a_strip_the_keys_are_still_the_grids() {
    for (field, text) in [(TrackField::Path, "a"), (TrackField::Delay, "5")] {
        for end in [Named::Enter, Named::Escape] {
            let mut window = Window::new(desk(|_| {}));
            let title = Message::Grid(Action::SelectTrack(TRACK, false));
            send(&mut window, title);
            press(&mut window, View::Mixer, DraftKey::Track(TRACK, field));
            window.type_text(text);
            window.key(Key::Named(end));
            assert_eq!(window.app.focus, Focus::Grid, "{field:?}, {end:?}");
            let before = window.app.project().tracks.len();
            window.chord(Key::Character("d".into()), Modifiers::COMMAND);
            let after = window.app.project().tracks.len();
            assert_eq!(after, before + 1, "{field:?}, {end:?}");
        }
    }
}

/// A click commits what was typed on a strip, and the keys stay where it landed; a save leaves them as they were.
#[test]
fn a_click_that_commits_a_strips_field_keeps_the_keys_where_it_lands() {
    let mut wrong = vec![];
    let output = desk(|_| {}).project().outputs[0].id;
    let latency = DraftKey::Output(output, OutputField::Latency);
    for (field, text) in [
        (DraftKey::Track(TRACK, TrackField::Path), "a"),
        (DraftKey::Track(TRACK, TrackField::Delay), "5"),
        (latency, "5"),
    ] {
        for (place, focus) in [
            ("the Detail View", Focus::Detail),
            ("the grid", Focus::Grid),
        ] {
            let mut window = Window::new(desk(|_| {}));
            press(&mut window, View::Mixer, field);
            window.type_text(text);
            assert_eq!(window.app.pending_field, Some(field));
            let before = window.app.project_revision();
            let at = match focus {
                Focus::Grid => iced::Point::new(612.0, 200.0),
                _ => iced::Point::new(1000.0, window.size().height - 40.0),
            };
            window.click(at);
            assert!(window.app.project_revision() > before, "{field:?}");
            if window.app.focus != focus {
                wrong.push(format!("{field:?}, {place}: {:?}", window.app.focus));
            }
        }
        // As a save does, with the Detail View active.
        let mut window = Window::new(desk(|_| {}));
        press(&mut window, View::Mixer, field);
        window.type_text(text);
        send(&mut window, Message::SetFocus(Focus::Detail));
        assert!(crate::typing::commit_all(&mut window.app).all_committed());
        if window.app.focus != Focus::Detail {
            wrong.push(format!("{field:?}, a save: {:?}", window.app.focus));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
