//! The clip editor's Script tab, and the marks of scripts in the grid.
use super::scenes::{Scene, clip_of, first_clip};
use super::*;
use crate::browser::scripts::tests::pictures;
use crate::inspector::{Message as Inspector, lane_view::EditorTab};
use crate::script_tab::Action;
use std::time::Duration;

pub(super) const ALL: &[Scene] = &[
    ("script-empty", || tab("")),
    ("script-applied", || tab(BEAT)),
    ("script-playing", playing),
    ("script-playing-dark", playing_dark),
    ("script-edited", edited),
    ("script-mistake", mistake),
    ("script-lua", || tab(LUA)),
    ("script-controls", controls),
    ("script-names", names),
    ("script-told", told),
    ("script-told-control", told_control),
    ("script-told-none", told_none),
    ("script-list", reference),
    ("script-list-misplaced", misplaced),
    ("script-list-names", reference_names),
    ("script-list-from-message", reference_message),
    ("script-grid", grid),
    ("script-least", least),
    ("script-example", example),
    ("scripts-open", pictures::opened),
    ("scripts-over-clip", pictures::over_a_clip),
    ("scripts-over-empty", pictures::over_an_empty_slot),
    ("scripts-refused", pictures::refused),
    ("scripts-dropped", pictures::dropped),
];

const BEAT: &str = "\
-- busy is a control on this track's Surface
control busy 70 0..100

kick = x... x... x... x.x.
kick  /kick {hit.level}
..x. ..x. in 1/2 swing 1/3  /hat {hit.level * 0.5}
  /light \"hat\" {hit.level}   -- the same hits
c3 e3 (g3 b3) c4  /synth {hit.note}
x?x? chance {surface.busy}  /click";

const LUA: &str = "\
lua
function play(beat)
  send(\"/drift\", math.sin(beat / 8))
end";

fn tab(script: &str) -> Window {
    let mut app = clip_of(super::scenes::LANES);
    let (track, slot) = first_clip(&app);
    let script = script.to_owned();
    let edit = ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    };
    app.engine.execute(Command::Edit(edit)).unwrap();
    let choose = Inspector::ChooseTab(track, slot, EditorTab::Script);
    boxes::send(&mut app, Message::Inspector(choose));
    Window::new(app)
}

/// The example set of rows, on its first scene's Script tab.
fn example() -> Window {
    let mut app = clip_of("../../examples/scripts.qtable");
    let (track, slot) = first_clip(&app);
    let choose = Inspector::ChooseTab(track, slot, EditorTab::Script);
    boxes::send(&mut app, Message::Inspector(choose));
    Window::new(app)
}

/// The beat as it plays, a little after its third beat: rows of three lengths reached, two that hit just now, and
/// messages that went a while ago.
fn playing() -> Window {
    lit_up(tab(BEAT))
}

/// The same with Highlight off.
fn playing_dark() -> Window {
    let mut window = tab(BEAT);
    let _ = window.app.remote.set_highlight_script(false);
    lit_up(window)
}

/// A page of 32 rows on four grids, half with two messages.
pub(super) fn busy() -> Window {
    let row = |n: usize| {
        let grid = ["1/4", "1/2", "1/8", "1/3"][n % 4];
        let more = if n.is_multiple_of(2) {
            "\n  /more {hit.level}"
        } else {
            ""
        };
        format!("x.xx (x x) x. in {grid}  /voice/{n} {{hit.level}}{more}")
    };
    let rows: Vec<_> = (0..32).map(row).collect();
    let mut window = tab(&rows.join("\n"));
    window.app.dividers.capture_detail_height(900.0);
    window
}

fn lit_up(mut window: Window) -> Window {
    use qtable_engine::model::BeatTime;
    let (track, slot) = first_clip(&window.app);
    let clip = window.app.project().clip(track, slot).unwrap().id;
    let ago = Duration::from_millis;
    let hits = [
        (5, 2, ago(20)),
        (6, 1, ago(150)),
        (8, 2, ago(20)),
        (9, 2, ago(250)),
    ];
    let at = BeatTime::from_beats(2).unwrap();
    crate::script_tab::pretend(&mut window.app, clip, at, &hits);
    window
}

/// The Detail View at its least height, in a window 1,024 wide.
fn least() -> Window {
    let mut window = edited();
    window
        .app
        .dividers
        .capture_detail_height(crate::style::detail::DEVICE_DETAIL_HEIGHT);
    window.sized(Size::new(1024.0, 768.0))
}

/// A script whose control the track lacks, applied: Add controls is lit, and the status bar says why.
fn controls() -> Window {
    let mut window = tab("");
    let text = BEAT.replace("0..100\n", "0..100\ncontrol tone 0.5\n");
    act(&mut window, Action::Pasted(Some(text)));
    act(&mut window, Action::Apply);
    window
}

/// The list of names, open in a message.
fn names() -> Window {
    let mut window = tab(BEAT);
    let text = crate::script_tab::TEXT;
    let focus = iced::advanced::widget::Id::new(text);
    window.operate(&mut iced::advanced::widget::operation::focusable::focus::<()>(focus));
    act(&mut window, Action::SelectAll);
    act(
        &mut window,
        Action::Pasted(Some("x... x... x.x. x...  /kick ".into())),
    );
    window.type_text("{hit.");
    window
}

/// The Info View on the word at the cursor, `column` of `line`.
fn told_at(line: usize, column: usize) -> Window {
    let mut window = tab(BEAT);
    window.app.chrome.info_open = true;
    at(&mut window, line, column);
    window
}

/// Puts the cursor there, and the keys in the text.
fn at(window: &mut Window, line: usize, column: usize) {
    let (track, slot) = first_clip(&window.app);
    let clip = window.app.project().clip(track, slot).unwrap().id;
    let page = window.app.scripts.page(clip).unwrap();
    page.text.select(line, column..column);
    let text = iced::advanced::widget::Id::new(crate::script_tab::TEXT);
    window.operate(&mut iced::advanced::widget::operation::focusable::focus::<()>(text));
    window.key(iced::keyboard::Key::Named(
        iced::keyboard::key::Named::Shift,
    ));
}

fn told() -> Window {
    told_at(5, 20)
}

/// A control that the track lacks and a line of the script gives.
fn told_control() -> Window {
    told_at(8, 24)
}

/// Show in Reference at `column` of `line`.
fn referred(line: usize, column: usize) -> Window {
    let mut window = told_at(line, column);
    act(&mut window, Action::Reference(None));
    window
}

fn reference() -> Window {
    referred(5, 20)
}

fn reference_names() -> Window {
    referred(5, 38)
}

/// The cursor in a brace among the marks, which no row takes, over rows that read one.
fn misplaced() -> Window {
    let mut window = tab(
        "X... {rand(0, 1)}  /kick\nxxxx chance {rand(20, 90)}  /hat {rand(0, 1)}\nxxxx chance 70  /hat 0.5",
    );
    window.app.chrome.info_open = true;
    at(&mut window, 0, 8);
    window
}

/// The Reference asked for from a message half typed in the Message field.
fn reference_message() -> Window {
    use crate::inspector::{Message as Inspector, lane_view::EditorTab};
    let mut window = told_at(5, 20);
    let at = window.app.selection.clip.expect("a clip is open");
    let key = crate::drafts::DraftKey::clip(at.track, at.slot, crate::drafts::ClipField::Message);
    let text = "/level {0.5 + 0.5 * sin(".to_owned();
    let asked = crate::browser::reference::Asked {
        key,
        caret: text.len() - 1,
        text: text.clone(),
        line: 0,
        single: false,
    };
    for message in [
        Inspector::ChooseTab(at.track, at.slot, EditorTab::Events),
        Inspector::Draft(key, text),
        Inspector::Ask(asked),
    ] {
        let _ = crate::update::update(&mut window.app, Message::Inspector(message));
    }
    window
}

/// A blank line, where the tab's own entry stands.
fn told_none() -> Window {
    told_at(2, 0)
}

/// Clips with a script that plays, with one that doesn't, in Lua, and turned off; in columns 104, 64 and 24 wide.
fn grid() -> Window {
    use qtable_engine::model::{BeatTime, Clip, ClipId, LIVE_CLIP_PALETTE, Track, TrackId};
    let clips = [
        ("No script", "", 0),
        ("Plays", BEAT, 0),
        ("Plays, a long name", BEAT, 9),
        ("A mistake", "x..? (", 2),
        ("Lua", LUA, 20),
        ("Red, a mistake", "x..? (", 14),
        ("Off", BEAT, 0),
        ("Off, a mistake", "x..? (", 0),
    ];
    let mut set = crate::files::new_project();
    let rows = set.scenes.len();
    for (at, width) in [(2, 64), (3, 24)] {
        let mut track = Track::new(TrackId(at), "Narrow", rows);
        track.width = Some(width);
        set.tracks.push(track);
    }
    for (column, track) in set.tracks.iter_mut().enumerate() {
        for (row, (name, script, colour)) in clips.into_iter().enumerate() {
            let id = ClipId((column * rows + row + 1) as u64);
            let length = BeatTime::from_beats(4).unwrap();
            let mut clip = Clip::new(id, name, length, LIVE_CLIP_PALETTE[colour]).unwrap();
            clip.script = script.into();
            clip.active = !name.starts_with("Off");
            track.slots[row].clip = Some(clip);
        }
    }
    let engine = qtable_engine::engine::Engine::new(set).unwrap();
    Window::new(crate::app::App::new(engine, "120".into(), None))
}

fn act(window: &mut Window, action: Action) {
    let (track, slot) = first_clip(&window.app);
    let clip = window.app.project().clip(track, slot).unwrap().id;
    let message = Message::Inspector(Inspector::Script(clip, action));
    let task = crate::update::update(&mut window.app, message);
    window.task(task);
}

/// The beat with a row changed and another put in, not applied.
fn edited() -> Window {
    let mut window = tab(BEAT);
    let text = BEAT.replace("swing 1/3", "swing 1/4").replace(
        "c3 e3 (g3 b3)",
        "xxxx xxxx in 1/4  /shaker {hit.level}\nc3 e3 (g3 b3)",
    );
    act(&mut window, Action::SelectAll);
    act(&mut window, Action::Pasted(Some(text)));
    window
}

/// The same, and a row that Apply refused.
fn mistake() -> Window {
    let mut window = tab(BEAT);
    let text = BEAT.replace("..x. ..x. in", "..x. snare in");
    act(&mut window, Action::SelectAll);
    act(&mut window, Action::Pasted(Some(text)));
    act(&mut window, Action::Apply);
    window
}

#[test]
fn the_beat_plays() {
    let beat = qtable_engine::clip_script::unplayable(BEAT);
    assert!(beat.is_none(), "{beat:?}");
}
