//! A name typed fast, through the whole window: its last letters and Return in one frame, before the app has
//! drawn the letters.
use crate::app::App;
use crate::completion::tests::desk;
use crate::control_focus::View;
use crate::device_chain::typing_tests::Window;
use crate::drafts::{ControlId, DraftKey, SceneField};
use crate::grid::Action;
use crate::messages::{EditMessage, Message};
use iced::keyboard::{Key, Modifiers, key::Named};
use qtable_engine::model::TrackId;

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
