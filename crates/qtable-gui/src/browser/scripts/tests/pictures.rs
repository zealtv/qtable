//! The section and its drags, for `theme_pictures`.
use super::window::{hold, slots, to};
use super::*;
use crate::device_chain::typing_tests::Window;

const HATS: &str = "-- Hats that thin out as busy falls\ncontrol busy 70 0..100\ncontrol tone 0.5\n\n\
    x?x? x?x? chance {surface.busy}  /hat {surface.tone}";

thread_local! {
    /// The library of the scene being drawn: the Browser looks at its folder again as time passes.
    static KEPT: std::cell::RefCell<Option<Shelf>> = const { std::cell::RefCell::new(None) };
}

/// The demo set with some scripts in the library, one of them chosen.
pub(crate) fn opened() -> Window {
    let shelf = Shelf::new("pictures");
    for name in [
        "Bass/Walk",
        "Drums/Four on the floor",
        "Drums/Offbeat",
        "Slow arp",
    ] {
        shelf.put(name, BEAT);
    }
    shelf.put("Drums/Thin hats", HATS);
    let mut app = crate::number_box_tests::load("../../examples/grid-demo.qtable");
    app.presets.use_folder(Some(shelf.0.clone()));
    app.chrome.info_open = true;
    crate::sidebar::show(&mut app, crate::sidebar::ColumnView::Browser);
    let task = presets::rescan(&mut app);
    drive(&mut app, task, true);
    expand(&mut app, &place("Drums"), Some(true));
    let hats = script("Drums/Thin hats");
    browser(&mut app, BrowserAction::Press(hats));
    browser(&mut app, BrowserAction::Cancel);
    let at = place("Drums/Thin hats");
    app.info.show(Id::ScriptPreset, Subject::Script(at));
    KEPT.set(Some(shelf));
    Window::new(app)
}

/// The same, with the script held over the first slot that `wanted` takes.
fn over(wanted: impl Fn(Option<&Clip>) -> bool) -> Window {
    let mut window = opened();
    hold(&mut window, "Drums/Thin hats");
    let mut slots = slots(&window.app);
    slots.sort_by(|(a, _), (b, _)| (a.y, a.x).partial_cmp(&(b.y, b.x)).unwrap());
    let found = slots
        .into_iter()
        .find(|(_, (track, slot))| *slot > 0 && wanted(window.app.project().clip(*track, *slot)));
    to(&mut window, found.unwrap().0.center());
    undrawn(window)
}

/// The window with nothing kept of what it has drawn, which a picture's own renderer can't take over.
fn undrawn(window: Window) -> Window {
    Window::new(window.app)
}

pub(crate) fn over_a_clip() -> Window {
    over(|clip| clip.is_some())
}

pub(crate) fn over_an_empty_slot() -> Window {
    over(|clip| clip.is_none())
}

/// Held over an Output, which takes none.
pub(crate) fn refused() -> Window {
    let mut window = opened();
    hold(&mut window, "Drums/Thin hats");
    let output = DropTarget::Column(window.app.project().outputs[0].id);
    let at = {
        let geometry = window.app.browser.geometry.borrow();
        let zone = geometry["outputs"].iter().find(|(_, on)| *on == output);
        zone.unwrap().0.center()
    };
    to(&mut window, at);
    undrawn(window)
}

/// Let go over a clip: its Script tab shows, and the status bar names the controls the track lacks.
pub(crate) fn dropped() -> Window {
    let mut window = over_a_clip();
    browser(&mut window.app, BrowserAction::Release);
    window
}
