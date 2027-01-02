//! A script dragged over the grid as the window draws it.
use super::*;
use crate::device_chain::typing_tests::Window;
use iced::{Event, mouse};

/// The slots a held script can go in, as drawn.
pub(super) fn slots(app: &App) -> Vec<(Rectangle, (TrackId, usize))> {
    let geometry = app.browser.geometry.borrow();
    let zones = geometry.values().flatten();
    let slots = zones.filter_map(|(bounds, target)| match *target {
        DropTarget::Slot { track, slot } => Some((*bounds, (track, slot))),
        _ => None,
    });
    slots.collect()
}

pub(super) fn to(window: &mut Window, position: Point) {
    window.cursor = position;
    window.event(Event::Mouse(mouse::Event::CursorMoved { position }));
}

/// Takes hold of a script in the Browser, and moves it over the grid, whose slots are then known.
pub(super) fn hold(window: &mut Window, name: &str) {
    window.app.cursor = Point::new(20.0, 300.0);
    send(
        &mut window.app,
        Message::Browser(BrowserAction::Press(script(name))),
    );
    to(window, Point::new(500.0, 400.0));
    to(window, Point::new(501.0, 400.0));
}

#[test]
fn each_slot_drawn_is_the_one_a_drop_lands_in() {
    let shelf = Shelf::new("window");
    shelf.put("Kick", BEAT);
    let mut app = crate::number_box_tests::load("../../examples/grid-demo.qtable");
    for at in app.project().scenes.len()..40 {
        let name = String::new();
        edit(&mut app, ProjectEdit::AddScene { at, name });
    }
    app.presets.use_folder(Some(shelf.0.clone()));
    send(
        &mut app,
        Message::ToggleRegion(crate::chrome::Region::Browser),
    );
    let mut window = Window::new(app);
    hold(&mut window, "Kick");
    let unscrolled = slots(&window.app);
    to(&mut window, unscrolled[0].0.center());
    // A wheel scrolls the rows under what is held.
    window.event(Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -250.0 },
    }));
    to(&mut window, unscrolled[1].0.center());
    let found = slots(&window.app);
    assert!(unscrolled.len() > 10 && found.len() > 10);
    assert!(found.iter().all(|(_, (_, slot))| *slot > 0), "scrolled");
    browser(&mut window.app, BrowserAction::Cancel);

    // A press there selects the same slot, whether near its top or its foot.
    // One cut by the edge of the rows may show no more than the gap under it.
    let whole: Vec<_> = (found.iter())
        .filter(|(bounds, _)| bounds.height > 20.0)
        .collect();
    for &&(bounds, at) in whole.iter().step_by(whole.len() / 8) {
        for y in [bounds.y + 1.0, bounds.y + bounds.height - 2.0] {
            window.rest();
            window.app.selection.clip = None;
            window.click(Point::new(bounds.x + bounds.width - 4.0, y));
            let selected = window.app.selection.clip.map(|at| (at.track, at.slot));
            assert_eq!(selected, Some(at), "at {y} of {bounds:?}");
        }
    }

    // And the script goes there.
    let empty = |app: &App, (track, slot)| app.project().clip(track, slot).is_none();
    let (bounds, at) = *(found.iter())
        .find(|(_, at)| empty(&window.app, *at))
        .expect("an empty slot shows");
    hold(&mut window, "Kick");
    to(&mut window, bounds.center());
    let drag = window.app.device_drag.as_ref().unwrap();
    assert_eq!(drag.over, Some(slot(at)));
    browser(&mut window.app, BrowserAction::Release);
    assert_eq!(held(&window.app, at), Some(("Kick", BEAT)));
}

#[test]
fn a_device_held_over_a_slot_still_goes_on_its_track() {
    let shelf = Shelf::new("device");
    let mut window = Window::new(open(&shelf, &["A", "B"]));
    let kind = qtable_engine::model::NewDevice::Particles;
    let press = BrowserAction::Press(Item::Device(kind));
    window.app.cursor = Point::new(20.0, 300.0);
    send(&mut window.app, Message::Browser(press));
    to(&mut window, Point::new(500.0, 400.0));
    to(&mut window, Point::new(501.0, 400.0));
    assert_eq!(slots(&window.app), []);
}
