//! Pictures of the whole window, drawn off screen, for proving that a change to the theme's code
//! changes nothing to the eye.
//!
//! `QTABLE_PICTURES=<folder> cargo nextest run -p qtable-gui theme_pictures --success-output final` draws every
//! scene here into that folder, one `.bmp` a scene (two pixels to the point) and `pictures.txt`, a line a
//! scene with a hash of its pixels. With `QTABLE_PICTURES_BEFORE=<folder>` as well, it compares each with
//! the picture of the same name there and prints how many pixels differ, failing if any does. With
//! `QTABLE_PICTURES_SENTINEL=1` every token is a loud colour of its own, to see what is drawn past the theme.
//! `QTABLE_PICTURES_ONLY=pads` draws only the scenes whose names start so (`pads,menu` for either).
//! `QTABLE_PICTURES_ZOOM=150` draws them at that zoom, each window keeping its size on the screen, and
//! `QTABLE_PICTURES_WINDOW=760x840` gives every window that size there.
//! `QTABLE_PICTURES_SCREEN=1` draws for a screen of one pixel to the point, not the two of a Retina one.
//! `QTABLE_PICTURES_THEME=Light` draws them in that theme.
//! `QTABLE_PICTURES_GPU=1` draws with iced's GPU renderer, the one the app uses on screen, still without a
//! window. Otherwise it is iced's software one, which differs from it in more than soft edges (iced 0.14, as
//! seen by 2026-12-29), so look at a new drawing with both:
//!
//! - it doesn't cut a canvas's text to the canvas, nor its shapes to a clip: where the Session grid's rows
//!   don't all fit, Main's scene names run down over the mixer, and what a zoomed clip shows runs over what
//!   stands beside the lanes;
//! - it blends evenly between a gradient's stops, and the GPU renderer eases, which `control::colour`'s ramps
//!   make too little to see;
//! - it fills a button under a clear border, as a menu's colour swatches have, and the GPU renderer doesn't.
//!
//! `sips -s format png <scene>.bmp --out <scene>.png` makes one to look at. Text is shaped by the machine's
//! own fonts, so pictures compare only with others from the same machine.
//!
//! Nothing moves in a scene: the engine is stopped, and a scene that shows playback writes the
//! snapshot it wants after the last tick.
use crate::app::App;
use crate::device_chain::typing_tests::{self, Window};
use crate::messages::Message;
use crate::number_box_tests as boxes;
use crate::theme_setting::ThemeChoice;
use iced::{Event, Point, Size, mouse};
use qtable_engine::edit::ProjectEdit;
use qtable_engine::engine::{Command, Engine, TriggeredSlot};
use qtable_engine::model::{BeatTime, NewDevice, TrackId};

mod foot_tests;
mod frame_cost;
mod ink_tests;
mod meter_tests;
mod scenes;
mod scripts;
mod selected_tests;
mod swap_tests;

/// Two pixels to the point, as on the Macs the app is mostly used on.
const SCALE: f32 = 2.0;

/// How many scenes draw at once: a picture is 20 MB, and the machine may be in use.
const WORKERS: usize = 4;

/// A bitmap file's header, with the three colour masks.
const HEADER: u32 = 66;

pub(crate) struct Picture {
    pub width: u32,
    pub height: u32,
    /// Four bytes a pixel, as the renderer gives them.
    pub pixels: Vec<u8>,
}

impl Picture {
    fn of(window: &mut Window) -> Self {
        Self::at(window, SCALE)
    }

    fn at(window: &mut Window, scale: f32) -> Self {
        let size = window.size();
        Self {
            width: (size.width * scale) as u32,
            height: (size.height * scale) as u32,
            pixels: window.picture(scale),
        }
    }

    /// How many pixels differ from `other`'s: all of them, if the two aren't one size.
    fn differing(&self, other: &Self) -> usize {
        if (self.width, self.height) != (other.width, other.height) {
            return self.pixels.len().max(other.pixels.len()) / 4;
        }
        // Whole rows first: a test build is slow at anything it does for each of five million pixels.
        let row = self.width as usize * 4;
        let rows = self.pixels.chunks(row).zip(other.pixels.chunks(row));
        rows.filter(|(a, b)| a != b)
            .flat_map(|(a, b)| a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0))
            .filter(|(a, b)| a != b)
            .count()
    }

    /// FNV-1a over the pixels, eight bytes at a time, for a list that says which pictures these were.
    fn hash(&self) -> u64 {
        let words = self.pixels.as_chunks::<8>().0.iter();
        words.fold(0xcbf2_9ce4_8422_2325, |hash, word| {
            (hash ^ u64::from_le_bytes(*word)).wrapping_mul(0x0100_0000_01b3)
        })
    }

    /// A 32-bit bitmap, its rows from the top, whose masks take the pixels in the order they come.
    fn to_bmp(&self) -> Vec<u8> {
        let bytes = self.pixels.len() as u32;
        let mut file = b"BM".to_vec();
        for word in [HEADER + bytes, 0, HEADER, 40, self.width] {
            file.extend(word.to_le_bytes());
        }
        file.extend((-(self.height as i32)).to_le_bytes());
        file.extend(1u16.to_le_bytes());
        file.extend(32u16.to_le_bytes());
        let (by_masks, density) = (3, 5669);
        for word in [by_masks, bytes, density, density, 0, 0] {
            file.extend(word.to_le_bytes());
        }
        for mask in [0xff_u32, 0xff00, 0xff_0000] {
            file.extend(mask.to_le_bytes());
        }
        file.extend(&self.pixels);
        file
    }

    /// Reads back what `to_bmp` wrote.
    fn from_bmp(mut file: Vec<u8>) -> Self {
        let pixels = file.split_off(HEADER as usize);
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap());
        Self {
            width: word(18),
            height: (word(22) as i32).unsigned_abs(),
            pixels,
        }
    }
}

/// Every scene there is a picture of.
fn scenes() -> impl Iterator<Item = &'static scenes::Scene> {
    scenes::ALL.iter().chain(scripts::ALL)
}

/// The renderer the app draws its window with, drawing off screen.
fn gpu() -> iced::Renderer {
    use iced::advanced::renderer::Headless;
    let size = iced::Pixels(crate::style::detail::TEXT_SIZE as f32);
    let made = iced::Renderer::new(iced::Font::DEFAULT, size, Some("wgpu"));
    iced::futures::executor::block_on(made).expect("a graphics card to draw with")
}

/// The window as `QTABLE_PICTURES_ZOOM` and `QTABLE_PICTURES_WINDOW` ask for it.
fn zoomed(window: &mut Window) -> Picture {
    let number = |text: &str| text.parse::<f32>().expect("a number");
    let size = match std::env::var("QTABLE_PICTURES_WINDOW") {
        Ok(text) => {
            let (width, height) = text.split_once('x').expect("<width>x<height>");
            Size::new(number(width), number(height))
        }
        Err(_) => window.size(),
    };
    let percent = std::env::var("QTABLE_PICTURES_ZOOM").map_or(100, |text| text.parse().unwrap());
    let zoom = crate::zoom::Zoom::of_percent(percent).expect("a zoom on offer");
    // A scene has no settings file: the zoom holds for this window only.
    let _ = window.app.remote.set_zoom(zoom);
    let size = size * (1.0 / zoom.factor());
    if size != window.size() {
        window.resize(size);
        boxes::send(&mut window.app, Message::WindowResized(size));
    }
    let screen = std::env::var("QTABLE_PICTURES_SCREEN").map_or(SCALE, |text| number(&text));
    crate::zoom::on_screen(&mut window.app, screen);
    Picture::at(window, screen * zoom.factor())
}

/// Draws every scene, and compares each with an earlier picture of it: see the top of this file.
#[test]
fn write() {
    let folder = |name| std::env::var_os(name).map(std::path::PathBuf::from);
    let Some(into) = folder("QTABLE_PICTURES") else {
        eprintln!("skipped: QTABLE_PICTURES names no folder");
        return;
    };
    let before = folder("QTABLE_PICTURES_BEFORE");
    let sentinel = std::env::var_os("QTABLE_PICTURES_SENTINEL").is_some();
    let only = std::env::var("QTABLE_PICTURES_ONLY").ok();
    std::fs::create_dir_all(&into).unwrap();
    // Each scene has a window and an engine of its own, so they draw side by side.
    let next = std::sync::atomic::AtomicUsize::new(0);
    let draw = || {
        let mut drawn = vec![];
        loop {
            let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some((name, scene)) = scenes().nth(at) else {
                return drawn;
            };
            if !only
                .as_ref()
                .is_none_or(|only| only.split(',').any(|start| name.starts_with(start)))
            {
                continue;
            }
            let mut window = scene();
            if sentinel {
                window.app.theme = crate::control::Theme::sentinel(0);
            }
            if let Ok(theme) = std::env::var("QTABLE_PICTURES_THEME") {
                let theme = ThemeChoice::of_name(&theme).expect("a theme on offer");
                // A scene has no settings file: the theme holds for this window only.
                let _ = window.app.remote.set_theme(theme);
                window.app.theme = theme.colours();
            }
            if std::env::var_os("QTABLE_PICTURES_GPU").is_some() {
                window.renderer = gpu();
            }
            let picture = zoomed(&mut window);
            std::fs::write(into.join(format!("{name}.bmp")), picture.to_bmp()).unwrap();
            let (width, height, hash) = (picture.width, picture.height, picture.hash());
            let line = format!("{name} {width}x{height} {hash:016x}\n");
            let differing = before.as_ref().map(|before| {
                let file = std::fs::read(before.join(format!("{name}.bmp")));
                let file = file.unwrap_or_else(|e| panic!("no earlier picture of {name}: {e}"));
                picture.differing(&Picture::from_bmp(file))
            });
            drawn.push((at, *name, line, differing, picture.pixels.len() / 4));
        }
    };
    let mut drawn: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS).map(|_| scope.spawn(draw)).collect();
        (workers.into_iter())
            .flat_map(|worker| worker.join().expect("every scene draws"))
            .collect()
    });
    drawn.sort_by_key(|(at, ..)| *at);
    let mut changed = 0;
    for (_, name, _, differing, all) in &drawn {
        if let Some(differing) = differing {
            eprintln!("{name}: {differing} of {all} pixels differ");
            changed += usize::from(*differing > 0);
        }
    }
    let list: String = drawn.into_iter().map(|(_, _, line, ..)| line).collect();
    std::fs::write(into.join("pictures.txt"), list).unwrap();
    assert_eq!(changed, 0, "{changed} pictures differ");
}

/// The compare sees one colour changed by one step of 255, and nothing where nothing changed.
#[test]
fn the_compare_sees_one_changed_colour() {
    let mut window = scenes::session();
    let before = Picture::of(&mut window);
    assert_eq!(Picture::of(&mut window).differing(&before), 0);
    let ink = &mut window.app.theme.chosen_default;
    ink.b += 1.0 / 255.0;
    let after = Picture::of(&mut window);
    let differing = after.differing(&before);
    assert!(
        differing > 0 && differing < before.pixels.len() / 40,
        "{differing}"
    );
    assert_eq!(after.differing(&Picture::from_bmp(after.to_bmp())), 0);
}
