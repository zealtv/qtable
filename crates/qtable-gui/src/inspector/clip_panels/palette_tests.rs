//! The clip inspector's colour chooser, read from the drawn window and clicked through it.
use crate::app::App;
use crate::control::LIVE_DARK;
use crate::detail_layout::LEFT_WIDTH;
use crate::device_chain::typing_tests::{SIZE, Window};
use crate::messages::{EditMessage, Message};
use crate::style::detail::{PANEL_SWATCH_WIDTH, SWATCH_GAP, SWATCH_HEIGHT};
use iced::Point;
use qtable_engine::engine::Engine;
use qtable_engine::model::{Colour, LIVE_CLIP_PALETTE};

const PER_ROW: usize = 14;

/// A window on a clip of `colour`, its chooser open.
fn chooser(colour: Colour) -> Window {
    let engine = Engine::new(crate::files::new_project()).unwrap();
    let mut app = App::new(engine, "120.00".into(), None);
    let track = app.project().tracks[0].id;
    for message in [
        Message::Grid(crate::grid::Action::Select(track, 0)),
        Message::Edit(EditMessage::CreateSelectedClip),
        Message::Grid(crate::grid::Action::OpenClip(track, 0)),
        Message::Inspector(super::Message::Colour(track, 0, colour)),
        Message::Inspector(super::Message::TogglePalette),
    ] {
        let _ = crate::update::update(&mut app, message);
    }
    Window::new(app)
}

fn clip_colour(window: &Window) -> Colour {
    let track = &window.app.project().tracks[0];
    track.slots[0].clip.as_ref().unwrap().colour
}

fn pixel(pixels: &[u8], x: usize, y: usize) -> [u8; 3] {
    let at = (y * SIZE.width as usize + x) * 4;
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

/// The top left of each swatch. The first palette colour also heads the track, so the chooser's is
/// the lowest of that colour in the inspector's column. It is placed by its middle, which a ring leaves
/// where it was.
fn swatches(pixels: &[u8]) -> Vec<(usize, usize)> {
    let first = LIVE_CLIP_PALETTE[0];
    let first = [first.red, first.green, first.blue];
    let (width, height) = (PANEL_SWATCH_WIDTH as usize, SWATCH_HEIGHT as usize);
    let (right, bottom) = (0..SIZE.height as usize)
        .rev()
        .find_map(|y| {
            let mut across = (0..LEFT_WIDTH as usize).rev();
            across
                .find(|&x| pixel(pixels, x, y) == first)
                .map(|x| (x, y))
        })
        .expect("the chooser shows the first palette colour");
    let same = |&(x, y): &(usize, usize)| pixel(pixels, x, y) == first;
    let across = (0..=right).rev().map(|x| (x, bottom)).take_while(same);
    let down = (0..=bottom).rev().map(|y| (right, y)).take_while(same);
    let middle = (
        right + 1 - across.count() / 2,
        bottom + 1 - down.count() / 2,
    );
    let (left, top) = (middle.0 - width / 2, middle.1 - height / 2);
    let gap = SWATCH_GAP as usize;
    (0..LIVE_CLIP_PALETTE.len())
        .map(|i| {
            let (row, column) = (i / PER_ROW, i % PER_ROW);
            (left + column * (width + gap), top + row * (height + gap))
        })
        .collect()
}

/// The palette places whose swatch wears the current colour's ring, read halfway down its left
/// edge: the chooser can sit on a half point, which blurs the corners.
fn lit(pixels: &[u8]) -> Vec<usize> {
    let ring = LIVE_DARK.clip_text_light.into_rgba8();
    let ringed = |&i: &usize| {
        let (x, y) = swatches(pixels)[i];
        let colour = LIVE_CLIP_PALETTE[i];
        let own = [colour.red, colour.green, colour.blue];
        own != ring[..3] && pixel(pixels, x, y + SWATCH_HEIGHT as usize / 2) == ring[..3]
    };
    (0..LIVE_CLIP_PALETTE.len()).filter(ringed).collect()
}

#[test]
fn the_chooser_offers_lives_palette_and_rings_the_clips_colour() {
    let pixels = chooser(LIVE_CLIP_PALETTE[20]).pixels();
    let (width, height) = (PANEL_SWATCH_WIDTH as usize, SWATCH_HEIGHT as usize);
    let shown: Vec<_> = swatches(&pixels)
        .into_iter()
        .map(|(x, y)| pixel(&pixels, x + width / 2, y + height / 2))
        .collect();
    let palette = LIVE_CLIP_PALETTE.map(|c| [c.red, c.green, c.blue]);
    assert_eq!(shown, palette);
    assert_eq!(lit(&pixels), [20]);
}

#[test]
fn a_click_on_a_swatch_recolours_the_clip_and_leaves_the_chooser_open() {
    let mut window = chooser(LIVE_CLIP_PALETTE[20]);
    for place in [0, 13, 14, 69] {
        let (x, y) = swatches(&window.pixels())[place];
        window.click(Point::new(x as f32 + 7.0, y as f32 + 7.0));
        assert_eq!(clip_colour(&window), LIVE_CLIP_PALETTE[place], "{place}");
        assert!(window.app.clip_view.palette_open);
    }
}

/// The chooser offered five colours of its own until 2026-12-27.
#[test]
fn a_clip_in_a_colour_the_palette_lacks_keeps_it_and_rings_nothing() {
    for (red, green, blue) in [
        (225, 90, 80),
        (240, 170, 70),
        (125, 195, 110),
        (85, 165, 205),
        (145, 120, 205),
    ] {
        let colour = Colour { red, green, blue };
        assert!(!LIVE_CLIP_PALETTE.contains(&colour));
        let mut window = chooser(colour);
        assert_eq!(lit(&window.pixels()), [0; 0]);
        assert_eq!(clip_colour(&window), colour);
    }
}
