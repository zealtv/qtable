//! Another clip shown with no press, as a launch from a controller does: its tab, and the keys.
use super::*;
use iced::Rectangle;
use iced::advanced::widget::{Operation, operation::Focusable};
use qtable_engine::model::{
    ControlRef, KeyName, KeySource, MappingId, MidiMessage, MidiSource, RemoteMapping, Source,
};
use qtable_remote::{Endpoint, Input};

const OTHER: &str = "x... /tom ";

/// The tab on the set's first clip, and the copy of it below, which holds `OTHER` and shows `shows`. Note 60 and the
/// key `q` launch the copy, note 61 the first.
fn two(script: &str, shows: EditorTab) -> (Tab, ClipId) {
    let mut tab = Tab::open(script);
    let (track, slot) = tab.place(tab.clip);
    tab.edit(ProjectEdit::DuplicateClip { track, slot });
    let (script, slot) = (OTHER.to_owned(), slot + 1);
    tab.edit(ProjectEdit::SetClipScript {
        track,
        slot,
        script,
    });
    let mut project = tab.window.app.project().clone();
    let other = project.clip(track, slot).unwrap().id;
    let note = |note| {
        Source::Midi(MidiSource {
            channel: 1,
            message: MidiMessage::Note(note),
        })
    };
    let key = Source::Key(KeySource {
        key: KeyName("q".into()),
    });
    for (source, slot) in [(note(60), slot), (key, slot), (note(61), slot - 1)] {
        let scene = project.scenes[slot].id;
        let id = MappingId(project.mappings.len() as u64 + 1);
        let control = ControlRef::ClipSlot { track, scene };
        let row = RemoteMapping::new(id, source, control, 0.0, 1.0);
        project.mappings.push(row);
    }
    let load = Command::LoadProject(project);
    tab.window.app.engine.execute(load).unwrap();
    tab.show(other);
    let choose = Inspector::ChooseTab(track, slot, shows);
    tab.send(Message::Inspector(choose));
    tab.show(tab.clip);
    tab.focus();
    (tab, other)
}

fn controller(tab: &mut Tab, note: u8) {
    for status in [0x90, 0x80] {
        let input = Input::Midi(vec![status, note, 100].into());
        tab.window
            .app
            .remote
            .ingress
            .push(Endpoint::Keyboard, input);
    }
    tab.send(Message::Remote(crate::remote::Action::Wake));
}

/// Where the text stands in the window.
pub(super) struct Area(pub(super) Option<Rectangle>);

impl Operation for Area {
    fn focusable(&mut self, id: Option<&Id>, bounds: Rectangle, _: &mut dyn Focusable) {
        if id == Some(&Id::new(TEXT)) {
            self.0 = Some(bounds);
        }
    }
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }
}

fn shown(tab: &Tab) -> ClipId {
    let app = &tab.window.app;
    let at = crate::detail_switch::shown_clip(app).unwrap();
    app.project().clip(at.track, at.slot).unwrap().id
}

fn playing(tab: &Tab) -> bool {
    tab.window.app.engine.snapshot().playing
}

/// Ticks until the set plays, or no longer does.
fn until_plays(tab: &mut Tab, plays: bool) {
    let begun = std::time::Instant::now();
    while playing(tab) != plays {
        assert!(begun.elapsed().as_secs() < 5, "playing: {}", !plays);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    tab.send(Message::Tick);
}

#[test]
fn letters_typed_on_reach_neither_text_nor_the_window() {
    for shows in [EditorTab::Script, EditorTab::Events] {
        let (mut tab, other) = two("one", shows);
        tab.window.type_text("1");
        controller(&mut tab, 60);
        assert_eq!(shown(&tab), other);
        until_plays(&mut tab, true);
        let content = tab.window.app.engine.content_id();
        let draws = tab.window.app.clip_view.editor.draw.on;
        tab.window.type_text("b0q");
        for key in [
            Named::Space,
            Named::Delete,
            Named::Backspace,
            Named::Enter,
            Named::Tab,
        ] {
            tab.window.key(Key::Named(key));
        }
        tab.command("d");
        tab.apply();
        std::thread::sleep(std::time::Duration::from_millis(50));
        let app = &tab.window.app;
        assert_eq!(app.engine.content_id(), content, "{shows:?}");
        assert_eq!(app.clip_view.editor.draw.on, draws);
        assert!(playing(&tab), "{shows:?}: Space was the text's");
        assert_eq!(shown(&tab), other);
        assert_eq!(tab.typed(tab.clip), "1one");
        if shows == EditorTab::Script {
            assert_eq!(tab.typed(other), OTHER);
        }
        // Back in the first, its text has no keys either.
        controller(&mut tab, 61);
        tab.window.type_text("2");
        assert_eq!(shown(&tab), tab.clip);
        assert_eq!(tab.typed(tab.clip), "1one");
        // After a pause they are the window's.
        tab.window.rest();
        tab.window.rest();
        tab.window.key(Key::Named(Named::Space));
        until_plays(&mut tab, false);
    }
}

#[test]
fn a_press_ends_the_wait() {
    let (mut tab, other) = two("one", EditorTab::Script);
    tab.window.type_text("1");
    controller(&mut tab, 60);
    let mut text = Area(None);
    tab.window.operate(&mut text);
    let at = text.0.expect("the text is shown").center();
    tab.window.click(at);
    tab.window.type_text("2");
    assert_eq!(tab.typed(other), format!("{OTHER}2"));
}

/// Typed by an input method, which the window shuts as the text goes.
#[test]
fn what_an_input_method_typed_is_typing_too() {
    use iced::advanced::input_method::Event as Input;
    let (mut tab, other) = two("one", EditorTab::Events);
    tab.window
        .event(iced::Event::InputMethod(Input::Commit("é".into())));
    assert_eq!(tab.typed(tab.clip), "éone");
    controller(&mut tab, 60);
    until_plays(&mut tab, true);
    tab.window.event(iced::Event::InputMethod(Input::Closed));
    let content = tab.window.app.engine.content_id();
    tab.window.key(Key::Named(Named::Delete));
    tab.window.key(Key::Named(Named::Space));
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(playing(&tab));
    assert_eq!(tab.window.app.engine.content_id(), content);
    assert_eq!(shown(&tab), other);
}

#[test]
fn escape_ends_the_wait_and_does_nothing_more() {
    let (mut tab, _) = two("one", EditorTab::Events);
    tab.window.type_text("1");
    controller(&mut tab, 60);
    until_plays(&mut tab, true);
    tab.window.key(Key::Named(Named::Escape));
    assert!(playing(&tab));
    tab.window.key(Key::Named(Named::Space));
    until_plays(&mut tab, false);
}

/// Typed on without a gap, the keys wait however long that lasts.
#[test]
fn the_wait_lasts_as_long_as_the_typing() {
    let (mut tab, other) = two("one", EditorTab::Script);
    tab.window.type_text("1");
    controller(&mut tab, 60);
    tab.window.type_text(&"and on ".repeat(20));
    until_plays(&mut tab, true);
    assert_eq!(tab.typed(other), OTHER);
}

#[test]
fn what_the_window_does_whoever_has_the_keys_it_does_at_once() {
    let (mut tab, other) = two("--", EditorTab::Script);
    tab.window.type_text("1");
    controller(&mut tab, 60);
    let content = tab.window.app.engine.content_id();
    let (track, slot) = tab.place(other);
    tab.edit(ProjectEdit::DeleteClip { track, slot });
    tab.window.type_text("2");
    tab.command("z");
    assert_eq!(tab.window.app.engine.content_id(), content);
}

#[test]
fn an_open_list_of_names_closes() {
    for shows in [EditorTab::Script, EditorTab::Events] {
        let (mut tab, other) = two("", shows);
        let told = |tab: &Tab| {
            let subject = tab.window.app.info.subject();
            matches!(subject, Some(crate::info::Subject::Offer(_)))
        };
        tab.window.type_text("x... /kick {hit.le");
        assert!(tab.window.covered(), "the list is open");
        assert!(told(&tab));
        controller(&mut tab, 60);
        assert!(!tab.window.covered());
        let drawn = iced::window::Event::RedrawRequested(std::time::Instant::now());
        tab.window.event(iced::Event::Window(drawn));
        tab.window.key(Key::Named(Named::Enter));
        if shows == EditorTab::Script {
            assert!(!told(&tab), "the Info View tells of a name");
            assert_eq!(tab.typed(other), OTHER);
        }
        controller(&mut tab, 61);
        assert!(!tab.window.covered());
        assert_eq!(tab.typed(tab.clip), "x... /kick {hit.le");
    }
}

/// What the clip at `slot` opens on, as far as the editor draws it.
fn tab_of(tab: &Tab, (track, slot): (TrackId, usize)) -> EditorTab {
    crate::inspector::lane_view::current(&tab.window.app, track, slot).tab
}

/// The window on a clip with lanes, whose tab nobody chose, and the place of another that holds `script` alone, which
/// note 60 launches.
fn beside(script: &str) -> (Tab, (TrackId, usize)) {
    let mut tab = Tab {
        window: Window::new(load(SET)),
        clip: ClipId(0),
    };
    let (track, slot, clip) = first(&tab.window.app);
    tab.clip = clip;
    let at = tab.window.app.project().scenes.len();
    let name = String::new();
    tab.edit(ProjectEdit::AddScene { at, name });
    tab.edit(ProjectEdit::CreateScriptClip {
        track,
        slot: at,
        name: "Only".into(),
        script: script.into(),
    });
    let mut project = tab.window.app.project().clone();
    let source = Source::Midi(MidiSource {
        channel: 1,
        message: MidiMessage::Note(60),
    });
    let control = ControlRef::ClipSlot {
        track,
        scene: project.scenes[at].id,
    };
    let row = RemoteMapping::new(MappingId(1), source, control, 0.0, 1.0);
    project.mappings = vec![row];
    // Launched, it is heard by nobody: the fixture's own port may be in use on the computer the test runs on.
    let main = project.main.output.as_mut().unwrap();
    main.destination.port = 9;
    let load = Command::LoadProject(project);
    tab.window.app.engine.execute(load).unwrap();
    tab.send(Message::Grid(crate::grid::Action::Select(track, slot)));
    assert_eq!(
        tab_of(&tab, (track, slot)),
        EditorTab::Overview,
        "it has lanes"
    );
    (tab, (track, at))
}

fn choose(tab: &mut Tab, (track, slot): (TrackId, usize), which: EditorTab) {
    tab.send(Message::Inspector(Inspector::ChooseTab(track, slot, which)));
}

/// Whether the text is in the window, and has the keys.
fn page(tab: &mut Tab) -> (bool, bool) {
    let mut text = Area(None);
    tab.window.operate(&mut text);
    let was = tab.pages().page(shown(tab)).map(|page| page.text.text());
    tab.window.type_text("-");
    let is = tab.pages().page(shown(tab)).map(|page| page.text.text());
    (text.0.is_some(), was != is)
}

#[test]
fn a_clip_with_only_a_script_opens_on_it_and_leaves_the_keys() {
    use crate::grid::Action as Grid;
    type Way = fn(&mut Tab, (TrackId, usize));
    let ways: [(&str, Way); 5] = [
        ("a click", |tab, (track, slot)| {
            tab.send(Message::Grid(Grid::Select(track, slot)));
        }),
        ("a double-click", |tab, (track, slot)| {
            tab.send(Message::Grid(Grid::OpenClip(track, slot)));
        }),
        ("its launch square", |tab, (track, slot)| {
            tab.send(Message::Grid(Grid::LaunchClip(track, slot)));
        }),
        ("a controller", |tab, _| controller(tab, 60)),
        ("an undo", |tab, (track, slot)| {
            tab.edit(ProjectEdit::DeleteClip { track, slot });
            tab.send(Message::Grid(Grid::Select(track, slot)));
            assert!(
                crate::detail_switch::shown_clip(&tab.window.app).is_none_or(|at| tab
                    .window
                    .app
                    .project()
                    .clip(at.track, at.slot)
                    .is_none())
            );
            tab.undo_app();
        }),
    ];
    for (way, go) in ways {
        let (mut tab, at) = beside(OTHER);
        tab.window.app.chrome.detail_open = true;
        go(&mut tab, at);
        let id = tab.window.app.project().clip(at.0, at.1).unwrap().id;
        assert_eq!(shown(&tab), id, "{way}");
        assert_eq!(tab_of(&tab, at), EditorTab::Script, "{way}");
        assert_eq!(page(&mut tab), (true, false), "{way}");
    }
}

#[test]
fn a_tab_chosen_for_it_stays_chosen() {
    for which in EditorTab::ALL {
        let (mut tab, at) = beside(OTHER);
        let other = tab.place(tab.clip);
        let select = |(track, slot)| Message::Grid(crate::grid::Action::Select(track, slot));
        tab.send(select(at));
        choose(&mut tab, at, which);
        tab.send(select(other));
        controller(&mut tab, 60);
        assert_eq!(tab_of(&tab, at), which);
    }
    // A press on the tab that shows chooses it too: lanes added later don't change where the clip opens.
    let (mut tab, at) = beside(OTHER);
    let other = tab.place(tab.clip);
    controller(&mut tab, 60);
    choose(&mut tab, at, EditorTab::Script);
    lane(&mut tab, at);
    tab.send(Message::Grid(crate::grid::Action::Select(other.0, other.1)));
    controller(&mut tab, 60);
    assert_eq!(tab_of(&tab, at), EditorTab::Script);
}

fn lane(tab: &mut Tab, (track, slot): (TrackId, usize)) {
    let edit = qtable_engine::edit::LaneEdit::AddMessage("/a 1".into());
    tab.edit(ProjectEdit::EditLane { track, slot, edit });
}

#[test]
fn what_a_clip_opens_on_is_settled_as_it_comes_on_show() {
    let (mut tab, at) = beside(OTHER);
    let other = tab.place(tab.clip);
    controller(&mut tab, 60);
    lane(&mut tab, at);
    assert_eq!(tab_of(&tab, at), EditorTab::Script, "the page stays put");
    tab.send(Message::Grid(crate::grid::Action::Select(other.0, other.1)));
    controller(&mut tab, 60);
    assert_eq!(tab_of(&tab, at), EditorTab::Overview, "it has a lane");
    tab.undo_app();
    assert_eq!(tab_of(&tab, at), EditorTab::Overview, "and so does this");
}

#[test]
fn a_clip_with_nothing_in_it_opens_on_overview() {
    let (mut tab, at) = beside(" \n");
    controller(&mut tab, 60);
    assert_eq!(tab_of(&tab, at), EditorTab::Overview);
}
