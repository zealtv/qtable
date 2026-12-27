//! The theme swapped twice on a window that has already drawn. A pixel that holds one of the first theme's
//! colours in both later pictures is in a layer that didn't redraw, and one that holds Dark's was drawn past
//! the theme.
use super::{Picture, scenes};
use crate::control::{LIVE_DARK, Theme};
use crate::device_chain::typing_tests::Window;
use crate::messages::Message;
use crate::theme_setting::ThemeChoice;
use crate::zoom::Zoom;
use qtable_engine::model::{Colour, LIVE_CLIP_PALETTE, Main};

/// The opaque colours of `theme` as the pixels hold them, with their names.
fn opaque(theme: &Theme) -> Vec<([u8; 4], &'static str)> {
    let tokens = Theme::NAMES.iter().map(|name| (theme.token(name), *name));
    let opaque = tokens.filter_map(|(colour, name)| Some((colour.filter(|c| c.a == 1.0)?, name)));
    opaque.map(|(c, name)| (c.into_rgba8(), name)).collect()
}

/// Whether the project may hold this colour itself, which no theme changes.
fn of_the_project(pixel: [u8; 4]) -> bool {
    let is = |c: &Colour| [c.red, c.green, c.blue, 255] == pixel;
    is(&Main::COLOUR) || LIVE_CLIP_PALETTE.iter().any(is)
}

/// The colours of `known` that stand at the same pixels in both pictures, though every token changed
/// between them: each with its name, how many pixels hold it, and where the first one is.
fn left_behind(
    known: &[([u8; 4], &'static str)],
    a: &Picture,
    b: &Picture,
) -> Vec<(&'static str, usize, (usize, usize))> {
    let mut counts = std::collections::BTreeMap::new();
    let row = a.width as usize * 4;
    for (y, (a, b)) in (a.pixels.chunks(row).zip(b.pixels.chunks(row))).enumerate() {
        let pixels = a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0);
        for (x, (a, b)) in pixels.enumerate() {
            if a == b
                && let Some((_, name)) = known.iter().find(|(colour, _)| colour == a)
            {
                counts.entry(*name).or_insert((0, (x, y))).0 += 1;
            }
        }
    }
    let counts = counts.into_iter();
    counts
        .map(|(name, (pixels, at))| (name, pixels, at))
        .collect()
}

fn swap(name: &str) {
    let (_, scene) = scenes::ALL.iter().find(|(n, _)| *n == name).unwrap();
    let mut window = scene();
    let mut draw = |turn| {
        window.app.theme = Theme::sentinel(turn);
        // One pixel to the point: a drawing is slow in a test build.
        Picture::at(&mut window, 1.0)
    };
    draw(2);
    let (once, twice) = (draw(0), draw(1));
    let kept = left_behind(&opaque(&Theme::sentinel(2)), &once, &twice);
    assert!(
        kept.is_empty(),
        "{name} keeps the theme before, as {kept:?}"
    );
    let mut dark = opaque(&LIVE_DARK);
    dark.retain(|(colour, _)| !of_the_project(*colour));
    let past = left_behind(&dark, &once, &twice);
    assert!(past.is_empty(), "{name} draws past the theme: {past:?}");
}

/// A window that has drawn in Dark, and is then given Light in Settings, draws as one that was Light from
/// the first: every pixel, whatever a canvas kept.
fn choose_light(name: &str) {
    let (_, scene) = scenes::ALL.iter().find(|(n, _)| *n == name).unwrap();
    let draw = |window: &mut _| Picture::at(window, 1.0);
    let light = |window: &mut Window| {
        let choice = crate::settings_pane::Action::SetTheme(ThemeChoice::Light);
        super::boxes::send(&mut window.app, Message::Settings(choice));
        draw(window)
    };
    let mut window = scene();
    let dark = draw(&mut window);
    let changed = light(&mut window);
    let fresh = light(&mut scene());
    assert_eq!(changed.differing(&fresh), 0, "{name} keeps some of Dark");
    let all = dark.pixels.len() / 4;
    assert!(changed.differing(&dark) > all / 2, "{name} hardly changed");
}

/// A window that has drawn at 100 %, and is then given another zoom in Settings, draws as one that had it
/// from the first. It covers as much of the screen at each.
fn choose_zoom(name: &str) {
    let (_, scene) = scenes::ALL.iter().find(|(n, _)| *n == name).unwrap();
    let percent = |percent| Zoom::of_percent(percent).expect("a zoom on offer");
    let draw = |window: &mut Window, zoom: Zoom| {
        let on_screen = window.size() * window.app.remote.zoom().factor();
        let choice = crate::settings_pane::Action::SetZoom(zoom);
        super::boxes::send(&mut window.app, Message::Settings(choice));
        let size = on_screen * (1.0 / zoom.factor());
        window.resize(size);
        super::boxes::send(&mut window.app, Message::WindowResized(size));
        Picture::at(window, zoom.factor())
    };
    let mut window = scene();
    // A plain screen, where every zoom but 100 % has lines to fit.
    crate::zoom::on_screen(&mut window.app, 1.0);
    draw(&mut window, percent(100));
    for zoom in [percent(125), percent(75), percent(150), percent(100)] {
        let changed = draw(&mut window, zoom);
        let mut fresh = scene();
        crate::zoom::on_screen(&mut fresh.app, 1.0);
        let fresh = draw(&mut fresh, zoom);
        assert_eq!(changed.differing(&fresh), 0, "{name} at {zoom:?}");
    }
}

#[test]
fn a_zoom_chosen_in_settings_repaints_the_session_view() {
    choose_zoom("session-playing");
}

#[test]
fn a_zoom_chosen_in_settings_repaints_the_clip_timeline() {
    choose_zoom("clip-events");
}

#[test]
fn a_zoom_chosen_in_settings_repaints_the_envelopes() {
    choose_zoom("clip-envelopes");
}

#[test]
fn light_chosen_in_settings_repaints_the_session_view() {
    choose_light("session-playing");
}

#[test]
fn light_chosen_in_settings_repaints_the_clip_timeline() {
    choose_light("clip-overview");
}

#[test]
fn light_chosen_in_settings_repaints_the_envelopes() {
    choose_light("clip-envelopes");
}

#[test]
fn light_chosen_in_settings_repaints_the_devices() {
    choose_light("devices");
}

#[test]
fn light_chosen_in_settings_repaints_the_pads() {
    choose_light("pads");
}

#[test]
fn the_session_view_follows_the_theme() {
    swap("session-playing");
}

#[test]
fn the_scene_view_follows_the_theme() {
    swap("scene");
}

#[test]
fn the_clip_timeline_follows_the_theme() {
    swap("clip-events");
}

#[test]
fn the_envelope_view_follows_the_theme() {
    swap("clip-envelopes");
}

#[test]
fn the_message_lanes_follow_the_theme() {
    swap("clip-triggers");
}

#[test]
fn the_device_chain_follows_the_theme() {
    swap("surface");
}

#[test]
fn the_mixer_follows_the_theme() {
    swap("mixer");
}

#[test]
fn the_monitor_view_follows_the_theme() {
    swap("monitor-view");
}

#[test]
fn the_mapping_list_follows_the_theme() {
    swap("map-mode");
}

#[test]
fn a_menu_follows_the_theme() {
    swap("menu-header");
}

#[test]
fn the_settings_pane_follows_the_theme() {
    swap("settings-midi");
}

#[test]
fn the_list_of_names_follows_the_theme() {
    swap("completion-two-surfaces");
}
