//! The selected argument shows in Light as much as it does in Dark: everywhere its ink draws an edge or a stem,
//! that is twice as thick in Light, whose edges at rest are nearly as dark.
use super::{Picture, scenes};
use crate::control::{LIVE_DARK, LIVE_LIGHT, Theme};
use crate::device_chain::typing_tests::Window;
use iced::Color;

/// How many pixels of `scene` the ink of a selected edge draws. It is made a colour nothing else has, since in
/// Dark a selected title's ground is the same colour.
fn drawn_in(scene: fn() -> Window, theme: Theme) -> usize {
    let ink = Color::from_rgb8(255, 0, 255);
    let mut window = scene();
    window.app.theme = Theme {
        selection_ink: ink,
        ..theme
    };
    let ink = ink.into_rgba8();
    let picture = Picture::of(&mut window);
    let pixels = picture.pixels.as_chunks::<4>().0.iter();
    pixels.filter(|pixel| **pixel == ink).count()
}

#[test]
fn what_is_selected_has_twice_the_ink_in_light() {
    let scenes: [scenes::Scene; 3] = [
        ("a Surface's argument", scenes::surface_argument),
        ("a Particles argument", scenes::particles_argument),
        ("a point of a span's lane", || scenes::clip_span(Some(1))),
    ];
    for (name, scene) in scenes {
        let dark = drawn_in(scene, LIVE_DARK);
        let light = drawn_in(scene, LIVE_LIGHT);
        assert!(dark > 50, "{name}: {dark} pixels in Dark");
        let times = light as f32 / dark as f32;
        assert!(
            times > 1.5,
            "{name}: {dark} pixels in Dark, {light} in Light"
        );
    }
}

/// A field the keys go to has an edge twice as thick as at rest, in both themes, and as much room inside.
#[test]
fn the_field_the_keys_go_to_has_twice_the_edge() {
    for (name, theme) in [("Dark", LIVE_DARK), ("Light", LIVE_LIGHT)] {
        let ink = Color::from_rgb8(255, 0, 255);
        let mut window = scenes::surface_field();
        window.app.theme = Theme {
            focus_stroke: ink,
            ..theme
        };
        let field = window.bounds(scenes::surface_default(&window.app));
        let picture = Picture::of(&mut window);
        let pixels = picture.pixels.as_chunks::<4>().0;
        let row = (field.center_y() * 2.0) as usize * picture.width as usize;
        let edge = (field.x * 2.0).round() as usize;
        let inked: Vec<usize> = (edge - 6..edge + 6)
            .filter(|x| pixels[row + x] == ink.into_rgba8())
            .collect();
        assert_eq!(inked, [edge - 2, edge - 1, edge, edge + 1], "{name}");
    }
}
