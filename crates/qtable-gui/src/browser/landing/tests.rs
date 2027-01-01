//! Drops from the Browser in the whole window: every press, move and release goes to the widgets as iced
//! delivers them, several moves to a frame, and the grid scrolls as it does on screen.
use super::*;
use crate::browser::Drag;
use crate::browser::receivers::{Action as Receivers, apps, discovery};
use crate::device_chain::typing_tests::{ANY_SCALE, Window};
use crate::messages::Message;
use crate::selection::ColumnOwner;
use iced::{Event, Point, Rectangle, Size, mouse, window};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine};
use std::time::{Duration, Instant};

const SIZE: Size = Size::new(1100.0, 900.0);
/// A height over the clip slots.
const ROWS: f32 = 150.0;

/// A window of `size` on a set with the named tracks, `outputs` Outputs and the Browser open.
fn window(size: Size, tracks: &[&str], outputs: u16) -> Window {
    let mut set = Project::default();
    let mut change = |edit| qtable_engine::edit::apply(&mut set, edit).unwrap();
    for name in tracks {
        let name = (*name).to_owned();
        change(ProjectEdit::AddTrack { name });
    }
    for n in 0..outputs {
        change(ProjectEdit::AddOutput {
            name: format!("Out {n}"),
            host: "127.0.0.1".into(),
            port: 9200 + n,
        });
    }
    let mut app = App::new(Engine::new(set).unwrap(), "120".into(), None);
    crate::sidebar::show(&mut app, crate::sidebar::ColumnView::Browser);
    app.chrome.outputs_open = outputs > 0;
    let mut window = Window::new(app).sized(size);
    window.event(Event::Window(window::Event::Opened {
        position: None,
        size,
    }));
    window.picture(ANY_SCALE);
    window
}

fn edit(window: &mut Window, edit: ProjectEdit) {
    assert!(crate::edit_actions::run_edit(
        &mut window.app,
        Command::Edit(edit)
    ));
    window.picture(ANY_SCALE);
}

/// Twelve tracks, which no window here shows at once.
fn many() -> Vec<String> {
    (1..=12).map(|n| format!("T{n}")).collect()
}

/// Pick `item` up in the Browser, where the pointer is, as its row does on a press.
fn pick_up(window: &mut Window, item: impl Into<Item>) {
    window.rest();
    window.cursor = Point::new(60.0, 300.0);
    window.event(Event::Mouse(mouse::Event::CursorMoved {
        position: window.cursor,
    }));
    let press = crate::browser::Action::Press(item.into());
    let task = crate::update::update(&mut window.app, Message::Browser(press));
    window.task(task);
}

/// Carry it to `to`, four moves to each of three frames.
fn carry(window: &mut Window, to: Point) {
    let from = window.cursor;
    for frame in 0..3 {
        let moves = (1..=4).map(|step| {
            let along = (frame * 4 + step) as f32 / 12.0;
            let position = from + (to - from) * along;
            Event::Mouse(mouse::Event::CursorMoved { position })
        });
        window.cursor = from + (to - from) * ((frame + 1) as f32 / 3.0);
        window.events(moves.collect());
    }
}

fn let_go(window: &mut Window) {
    let up = mouse::Event::ButtonReleased(mouse::Button::Left);
    window.event(Event::Mouse(up));
    window.picture(ANY_SCALE);
}

/// Hold still until the grid has scrolled as far as it goes that way: a frame is as long as one step of the
/// scroll may be.
fn hold(window: &mut Window) {
    let start = Instant::now();
    let offset = |window: &Window| {
        let zones = window.app.browser.geometry.borrow();
        zones.scrolls.tracks.get().x
    };
    let mut still = 0;
    for frame in 0..200 {
        let before = offset(window);
        let now = start + Duration::from_millis(50 * frame);
        window.event(Event::Window(window::Event::RedrawRequested(now)));
        still = if offset(window) == before {
            still + 1
        } else {
            0
        };
        // Longer than the wait.
        if still > 8 {
            return;
        }
    }
    panic!("it still scrolls");
}

fn held(window: &Window) -> &Drag {
    window.app.device_drag.as_ref().expect("still held")
}

/// The words beside the pointer as they are drawn.
fn words(window: &mut Window) -> (String, Rectangle) {
    use iced::advanced::widget::{Id, Operation};
    struct Last(Option<(String, Rectangle)>);
    impl Operation for Last {
        fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
            operate(self);
        }
        fn text(&mut self, _: Option<&Id>, bounds: Rectangle, text: &str) {
            self.0 = Some((text.to_owned(), bounds));
        }
    }
    let mut last = Last(None);
    // They lie over everything else, so they come last.
    window.operate(&mut last);
    last.0.unwrap()
}

/// The empty space right of the tracks as last drawn, in the slots' part or the headings'.
fn space(window: &Window, part: &str) -> Option<Rectangle> {
    let zones = window.app.browser.geometry.borrow();
    let mut empty = zones[part].iter().filter(|(_, t)| *t == DropTarget::Empty);
    empty.next().map(|(zone, _)| *zone)
}

fn column(window: &Window, part: &str, track: TrackId) -> Option<Rectangle> {
    let zones = window.app.browser.geometry.borrow();
    let mut found = zones[part]
        .iter()
        .filter(|(_, t)| *t == DropTarget::Column(track));
    found.next().map(|(zone, _)| *zone)
}

/// The track a drop just made, which is selected, whole in view, and shows its one device.
fn made(window: &Window) -> qtable_engine::model::Track {
    let app = &window.app;
    let track = app.project().tracks.last().unwrap().clone();
    assert_eq!(app.selection.owner, Some(ColumnOwner::Track(track.id)));
    assert_eq!(app.selection.tracks, [track.id]);
    assert_eq!(app.selection.devices, [track.devices[0].id]);
    assert_eq!(track.devices.len(), 1);
    assert_eq!(track.group, None, "outside any group");
    assert!(app.chrome.detail_open);
    let shown = column(window, "tracks-header", track.id).expect("in view");
    let layout = crate::grid::layout::columns(app.project(), Region::Tracks);
    assert_eq!(shown.width, layout.last().unwrap().width, "whole");
    track
}

fn undo(window: &mut Window) {
    let _ = crate::undo::update(&mut window.app, crate::undo::Step::Undo);
}

/// An app that takes OSC, heard on the network.
fn announce(window: &mut Window, name: &str, port: u16) -> Item {
    let known = &apps::KNOWN[0];
    let found = discovery::Found {
        fullname: format!("{name}.{}", known.service),
        name: name.to_owned(),
        address: std::net::Ipv4Addr::LOCALHOST,
        advertised: vec![std::net::Ipv4Addr::LOCALHOST],
        port,
    };
    let event = discovery::Event::App(known, found);
    let message = Message::Receivers(Receivers::Discovered(event));
    let _ = crate::update::update(&mut window.app, message);
    let id = window.app.receivers.apps().last().unwrap().id.clone();
    Item::App(id)
}

/// Each kind of device, in the slots' part and the headings': the bar and the words say it gets a track; a
/// source names that track, a processor doesn't; one undo takes back both.
#[test]
fn every_kind_of_device_dropped_in_the_empty_space_gets_a_track() {
    for &kind in NewDevice::ALL {
        for part in ["tracks", "tracks-header"] {
            let mut window = window(SIZE, &["A", "B"], 1);
            let before = window.app.project().clone();
            pick_up(&mut window, kind);
            let at = space(&window, part).unwrap().center();
            carry(&mut window, at);
            assert_eq!(held(&window).over, Some(DropTarget::Empty), "{kind:?}");
            assert_eq!(held(&window).refused, None);
            assert_eq!(words(&mut window).0, format!("New track: {}", kind.name()));
            let_go(&mut window);
            assert_eq!(window.app.project().tracks.len(), 3, "{kind:?}");
            let track = made(&window);
            let name = match kind.role() {
                DeviceRole::Source => kind.name(),
                DeviceRole::Processor | DeviceRole::Modulator => "Track 3",
            };
            assert_eq!(track.name, name);
            assert_eq!(track.devices[0].name, kind.name());
            assert_eq!(window.app.engine.undo_label(), Some("Add Device"));
            undo(&mut window);
            assert_eq!(window.app.project().tracks, before.tracks, "{kind:?}");
            assert!(!window.app.engine.can_undo(), "one step");
        }
    }
}

/// The bar stands at the end of the last track, down its headings and its slots, and only while a drop there
/// would make a track.
#[test]
fn a_bar_shows_where_the_new_track_goes() {
    let mut window = window(SIZE, &["A", "B"], 1);
    let app = announce(&mut window, "Mixer", 9123);
    let last = window.app.project().tracks[1].id;
    let at = column(&window, "tracks", last).unwrap();
    let ink = |window: &mut Window, y: f32| {
        let pixels = window.picture(1.0);
        let x = (at.x + at.width + 1.0) as usize;
        let from = (y as usize * SIZE.width as usize + x) * 4;
        [pixels[from], pixels[from + 1], pixels[from + 2]]
    };
    let head = column(&window, "tracks-header", last).unwrap().center_y();
    let bare = [head, ROWS].map(|y| ink(&mut window, y));
    pick_up(&mut window, NewDevice::Particles);
    let space = space(&window, "tracks").unwrap();
    carry(&mut window, Point::new(space.center_x(), ROWS));
    assert_eq!(held(&window).over, Some(DropTarget::Empty));
    assert_ne!(ink(&mut window, ROWS), bare[1]);
    assert_ne!(ink(&mut window, head), bare[0]);
    // An app's Output goes among the Outputs, and shows no bar here.
    let _ = crate::update::update(
        &mut window.app,
        Message::Browser(crate::browser::Action::Cancel),
    );
    pick_up(&mut window, app);
    carry(&mut window, Point::new(space.center_x(), ROWS));
    assert_eq!(held(&window).over, Some(DropTarget::Outputs));
    assert_eq!([head, ROWS].map(|y| ink(&mut window, y)), bare);
}

/// With more tracks than fit, a drag held at the edge scrolls to the space at the far end, and a drop there is
/// brought into view: from the start of the grid, and from one scrolled along already.
#[test]
fn a_held_drag_scrolls_to_the_empty_space_and_the_new_track_is_shown() {
    let names = many();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for along in [0, 300] {
        let mut window = window(SIZE, &names, 1);
        window.task(crate::grid::scroll_columns(Region::Tracks, false, along));
        window.picture(ANY_SCALE);
        assert_eq!(space(&window, "tracks"), None, "out of view");
        let first = window.app.project().tracks[0].id;
        assert_eq!(column(&window, "tracks", first).is_none(), along > 0);
        let edge = {
            let zones = window.app.browser.geometry.borrow();
            let last = zones["tracks"].iter().map(|(zone, _)| zone);
            last.fold(0.0_f32, |edge, zone| edge.max(zone.x + zone.width))
        };
        pick_up(&mut window, NewDevice::Particles);
        carry(&mut window, Point::new(edge - 4.0, ROWS));
        assert_ne!(held(&window).over, Some(DropTarget::Empty));
        hold(&mut window);
        assert_eq!(held(&window).over, Some(DropTarget::Empty), "from {along}");
        assert_eq!(words(&mut window).0, "New track: Particles");
        let_go(&mut window);
        assert_eq!(window.app.project().tracks.len(), 13);
        assert_eq!(made(&window).name, "Particles");
    }
}

/// However little space the tracks leave, some can be reached: where a sliver is left the grid scrolls to more.
#[test]
fn the_empty_space_narrowed_to_a_strip_takes_a_drop() {
    let names = ["A", "B", "C", "D"];
    let whole = window(SIZE, &names, 0);
    let slack = space(&whole, "tracks").unwrap().width;
    drop(whole);
    for left in [0.0, 1.0, 8.0, 19.0, 30.0, 60.0] {
        let size = Size::new(SIZE.width - slack + left, SIZE.height);
        let mut window = window(size, &names, 0);
        pick_up(&mut window, NewDevice::Triggers);
        let last = window.app.project().tracks[3].id;
        let last = column(&window, "tracks", last).unwrap();
        // Just inside the view's edge, over the last track where no strip is left.
        let at = last.x + last.width + left - 3.0;
        carry(&mut window, Point::new(at, ROWS));
        hold(&mut window);
        assert_eq!(held(&window).over, Some(DropTarget::Empty), "{left} left");
        let_go(&mut window);
        assert_eq!(window.app.project().tracks.len(), 5, "{left} left");
        assert_eq!(made(&window).name, "Triggers");
    }
}

/// Right of a group that ends the set, open or folded, the new track stands outside it.
#[test]
fn a_track_made_right_of_a_group_is_outside_it() {
    for folded in [false, true] {
        let mut window = window(SIZE, &["A", "B"], 0);
        let tracks = vec![window.app.project().tracks[1].id];
        edit(&mut window, ProjectEdit::CreateGroup { tracks });
        let group = window.app.project().group_tracks().next().unwrap().id;
        if folded {
            edit(&mut window, ProjectEdit::SetGroupFolded { group, folded });
        }
        pick_up(&mut window, NewDevice::Surface);
        let space = space(&window, "tracks").unwrap();
        // The nearest it can be to the group.
        carry(&mut window, Point::new(space.x + 2.0, space.center_y()));
        assert_eq!(held(&window).over, Some(DropTarget::Empty));
        let_go(&mut window);
        assert_eq!(made(&window).name, "Control Surface", "folded {folded}");
        assert_eq!(window.app.project().tracks.len(), 4);
    }
}

#[test]
fn a_set_with_no_tracks_takes_a_drop() {
    let mut window = window(SIZE, &[], 0);
    pick_up(&mut window, NewDevice::Delivery);
    let space = space(&window, "tracks").unwrap();
    carry(&mut window, Point::new(space.x + 5.0, space.center_y()));
    assert_eq!(held(&window).over, Some(DropTarget::Empty));
    let_go(&mut window);
    assert_eq!(made(&window).name, "Track 1");
    assert_eq!(window.app.project().tracks.len(), 1);
}

/// In the empty space an app makes its Output, the bar standing among the Outputs, and those scroll to it.
#[test]
fn an_app_dropped_in_the_empty_space_shows_its_new_output() {
    let mut window = window(SIZE, &["A"], 12);
    let app = announce(&mut window, "Mixer", 9123);
    let tracks = window.app.project().tracks.clone();
    pick_up(&mut window, app);
    let at = space(&window, "tracks").unwrap().center();
    carry(&mut window, at);
    assert_eq!(held(&window).over, Some(DropTarget::Outputs));
    assert_eq!(words(&mut window).0, "New Output: Mixer");
    let_go(&mut window);
    assert_eq!(window.app.project().tracks, tracks);
    let output = window.app.project().outputs.last().unwrap().id;
    assert_eq!(window.app.selection.owner, Some(ColumnOwner::Track(output)));
    let shown = column(&window, "outputs-header", output).expect("in view");
    let layout = crate::grid::layout::columns(window.app.project(), Region::Outputs);
    assert_eq!(shown.width, layout.last().unwrap().width, "whole");
}

/// On a track an app routes it; the Outputs, shut or scrolled elsewhere, come to show the one it sends to,
/// and the track is what is selected.
#[test]
fn an_app_dropped_on_a_track_shows_the_output_it_now_sends_to() {
    for open in [true, false] {
        let mut window = window(SIZE, &["A", "B"], 12);
        window.app.chrome.outputs_open = open;
        window.picture(ANY_SCALE);
        let app = announce(&mut window, "Mixer", 9123);
        let b = window.app.project().tracks[1].id;
        pick_up(&mut window, app);
        let at = column(&window, "tracks", b).unwrap().center();
        carry(&mut window, at);
        assert_eq!(held(&window).over, Some(DropTarget::Column(b)));
        assert_eq!(words(&mut window).0, "Send B to Mixer");
        let_go(&mut window);
        let output = window.app.project().outputs.last().unwrap().id;
        assert!(window.app.project().resolved_route(b).contains(&output));
        assert_eq!(window.app.selection.owner, Some(ColumnOwner::Track(b)));
        assert!(
            column(&window, "outputs-header", output).is_some(),
            "{open}"
        );
    }
}

/// Near the window's right edge the words stand left of the pointer, on one line, inside the window.
#[test]
fn the_words_beside_the_pointer_stay_whole_at_the_right_edge() {
    let mut window = window(SIZE, &["A"], 1);
    let app = announce(&mut window, "Mixer", 9123);
    let main = window.app.project().main.id;
    let over = column(&window, "main", main).unwrap();
    pick_up(&mut window, app);
    for x in [over.x + 2.0, over.center_x(), over.x + over.width - 1.0] {
        carry(&mut window, Point::new(x, over.center_y()));
        let (said, bounds) = words(&mut window);
        assert_eq!(said, NO_ROUTE);
        assert!(bounds.x > 0.0 && bounds.x + bounds.width < x, "{bounds:?}");
        assert!(bounds.height < 20.0, "one line: {bounds:?}");
    }
    // With room for them they stand at its right.
    let at = Point::new(300.0, over.center_y());
    carry(&mut window, at);
    assert!(words(&mut window).1.x > at.x);
}

/// Every place, for a source, a processor and an app: what lights and what is said.
#[test]
fn each_place_means_one_thing_for_each_kind_of_item() {
    let mut window = window(SIZE, &["A", "B"], 1);
    let app = announce(&mut window, "Mixer", 9123);
    let tracks = vec![window.app.project().tracks[1].id];
    edit(&mut window, ProjectEdit::CreateGroup { tracks });
    let set = window.app.project();
    let a = set.tracks[0].id;
    let group = set.group_tracks().next().unwrap();
    let (group, group_name) = (group.id, group.name.clone());
    let (output, main) = (set.outputs[0].id, set.main.id);
    let column = DropTarget::Column;
    let chain = DropTarget::Chain {
        track: a,
        before: None,
    };
    let source = Item::Device(NewDevice::Particles);
    let processor = Item::Device(NewDevice::Remap);
    let no_clips = "Particles needs a track with clips";
    let to_group = format!("Send {group_name} to Mixer");
    let (new, new_output) = (DropTarget::Empty, DropTarget::Outputs);
    let rows = [
        (&source, column(a), Some(column(a)), "Particles"),
        (&source, chain, Some(chain), "Particles"),
        (&source, column(group), None, no_clips),
        (&source, column(output), None, no_clips),
        (&source, column(main), None, no_clips),
        (&source, new, Some(new), "New track: Particles"),
        (&source, new_output, None, NO_TRACK),
        (&processor, column(a), Some(column(a)), "Remap"),
        (&processor, column(group), Some(column(group)), "Remap"),
        (&processor, column(output), Some(column(output)), "Remap"),
        (&processor, column(main), Some(column(main)), "Remap"),
        (&processor, new, Some(new), "New track: Remap"),
        (&processor, new_output, None, NO_TRACK),
        (&app, column(a), Some(column(a)), "Send A to Mixer"),
        (&app, chain, Some(column(a)), "Send A to Mixer"),
        (&app, column(group), Some(column(group)), to_group.as_str()),
        (&app, column(output), Some(new_output), "New Output: Mixer"),
        (&app, column(main), None, NO_ROUTE),
        (&app, new, Some(new_output), "New Output: Mixer"),
        (&app, new_output, Some(new_output), "New Output: Mixer"),
    ];
    for (item, place, lights, said) in rows {
        let name = match item {
            Item::Device(kind) => kind.name(),
            _ => "Mixer",
        };
        let got = match landing(&window.app, item, place) {
            Ok(landing) => (landing.mark(), landing.words(window.app.project(), name)),
            Err(refused) => (None, refused),
        };
        assert_eq!(got, (lights, said.to_owned()), "{name} on {place:?}");
    }
}
