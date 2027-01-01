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

/// Draws what has the keys in `scene` at `percent`, and checks that its outline is whole on all four sides, twice
/// as thick as an edge at rest, with nothing left of the field's own edge inside it.
fn outline_is_whole(
    name: &str,
    percent: u32,
    scene: impl Fn() -> (Window, crate::drafts::ControlId),
) {
    let (ink, edge) = (Color::from_rgb8(255, 0, 255), Color::from_rgb8(0, 255, 1));
    let (mut window, control) = scene();
    window.app.theme = Theme {
        focus_stroke: ink,
        chosen_default: edge,
        ..LIVE_LIGHT
    };
    let zoom = crate::zoom::Zoom::of_percent(percent).unwrap();
    let _ = window.app.remote.set_zoom(zoom);
    crate::zoom::on_screen(&mut window.app, super::SCALE);
    let scale = super::SCALE * zoom.factor();
    let field = window.bounds(control) * scale;
    let picture = Picture::at(&mut window, scale);
    let pixels = picture.pixels.as_chunks::<4>().0;
    let of = |x: i32, y: i32, colour: Color| {
        pixels[y as usize * picture.width as usize + x as usize] == colour.into_rgba8()
    };
    let (middle, centre) = (field.center_x() as i32, field.center_y() as i32);
    let near = |at: f32| (at.round() as i32 - 9)..(at.round() as i32 + 9);
    let sides = [
        (
            "left",
            near(field.x).filter(|x| of(*x, centre, ink)).count(),
        ),
        (
            "right",
            (near(field.x + field.width).filter(|x| of(*x, centre, ink))).count(),
        ),
        ("top", near(field.y).filter(|y| of(middle, *y, ink)).count()),
        (
            "bottom",
            (near(field.y + field.height).filter(|y| of(middle, *y, ink))).count(),
        ),
    ];
    let line = (window.app.theme.pixels.line(1.0) * scale).round() as usize;
    for (side, inked) in sides {
        assert_eq!(inked, 2 * line, "{name} at {percent} %, its {side}");
    }
    let left = near(field.x).filter(|x| of(*x, centre, edge)).count()
        + near(field.y).filter(|y| of(middle, *y, edge)).count();
    assert_eq!(left, 0, "{name} at {percent} %: its own edge shows inside");
}

type LfoNumber = fn(&qtable_engine::model::ModulationRow) -> crate::drafts::LfoField;

const DEPTH: LfoNumber = |row| crate::drafts::LfoField::Depth(row.id);
const CURVE: LfoNumber = |row| crate::drafts::LfoField::Curve(row.id);
const PHASE: LfoNumber =
    |_| crate::drafts::LfoField::Parameter(qtable_engine::model::LfoParameter::Phase);

/// A number on an LFO's own face.
fn on_its_face(name: &str, percent: u32, field: LfoNumber) {
    outline_is_whole(name, percent, || {
        let mut window = scenes::lfo(2);
        let view = crate::control_focus::View::Track;
        let control = scenes::press_number(&mut window, view, 0, field);
        (window, control)
    });
}

/// A number of its row in the Mod tab, the second, which is the one selected.
fn in_the_mod_tab(name: &str, percent: u32, field: LfoNumber) {
    outline_is_whole(name, percent, || {
        let mut window = scenes::mod_tab::of_an_lfo();
        let view = crate::control_focus::View::Modulation;
        let control = scenes::press_number(&mut window, view, 1, field);
        (window, control)
    });
}

// A test a picture, so that they draw side by side.
macro_rules! whole_outlines {
    ($($test:ident: $place:ident($name:literal, $percent:literal, $field:ident);)*) => {
        $(#[test]
        fn $test() {
            $place($name, $percent, $field);
        })*
    };
}

whole_outlines! {
    an_lfos_depth_has_a_whole_outline_at_75: on_its_face("Depth", 75, DEPTH);
    an_lfos_depth_has_a_whole_outline_at_100: on_its_face("Depth", 100, DEPTH);
    an_lfos_depth_has_a_whole_outline_at_125: on_its_face("Depth", 125, DEPTH);
    an_lfos_depth_has_a_whole_outline_at_150: on_its_face("Depth", 150, DEPTH);
    an_lfos_phase_has_a_whole_outline_at_100: on_its_face("Phase", 100, PHASE);
    an_lfos_phase_has_a_whole_outline_at_125: on_its_face("Phase", 125, PHASE);
    a_mod_tabs_depth_has_a_whole_outline_at_75: in_the_mod_tab("Depth", 75, DEPTH);
    a_mod_tabs_depth_has_a_whole_outline_at_100: in_the_mod_tab("Depth", 100, DEPTH);
    a_mod_tabs_depth_has_a_whole_outline_at_125: in_the_mod_tab("Depth", 125, DEPTH);
    a_mod_tabs_depth_has_a_whole_outline_at_150: in_the_mod_tab("Depth", 150, DEPTH);
    a_mod_tabs_curve_has_a_whole_outline_at_100: in_the_mod_tab("Curve", 100, CURVE);
    a_mod_tabs_curve_has_a_whole_outline_at_125: in_the_mod_tab("Curve", 125, CURVE);
}
