use super::*;
use crate::control::pixels::Pixels;
use crate::control::theme::ink_on;
use crate::control::{LIVE_DARK, LIVE_LIGHT};
use crate::grid::{CELL_H, Cell, CellStatus, cache};
use iced::advanced::graphics::geometry::Renderer as _;
use iced::advanced::{Renderer as _, renderer::Headless};
use qtable_engine::model::{BeatTime, LIVE_CLIP_PALETTE};

const PLAYS: &str = "x... /kick 1";
const SILENT: &str = "x..? (";

fn clip(script: &str) -> Clip {
    let length = BeatTime::from_beats(4).unwrap();
    let mut clip = Clip::new(ClipId(1), "", length, LIVE_CLIP_PALETTE[0]).unwrap();
    clip.script = script.into();
    clip
}

/// The clip's slot, `width` wide, as rows of pixels, `scale` of them to the point.
fn slot(theme: &Theme, clip: &Clip, width: f32, scale: f32) -> Vec<Vec<[u8; 4]>> {
    let cell = Cell {
        clip: Some(clip),
        script: Marks::default().of(clip),
        stop_button: true,
        status: CellStatus::Stopped,
        follow_queued: false,
        selected: false,
        ghost: false,
    };
    let mut renderer = crate::grid::test_renderer();
    let size = Size::new(width, CELL_H);
    renderer.reset(Rectangle::with_size(size * scale));
    let mut frame = Frame::new(&renderer, Pixels::of(1.0, scale), size);
    let names = cache::Names::default();
    draw::clip_slot(theme, &mut frame, &cell, Point::ORIGIN, width, &names);
    renderer.draw_geometry(frame.into_geometry());
    let whole = Size::new((width * scale) as u32, (CELL_H * scale) as u32);
    let pixels = renderer.screenshot(whole, 1.0, Color::BLACK);
    let rows = pixels.as_chunks::<4>().0.chunks(whole.width as usize);
    rows.map(<[[u8; 4]]>::to_vec).collect()
}

fn count(image: &[Vec<[u8; 4]>], of: Color) -> usize {
    let of = of.into_rgba8();
    image.iter().flatten().filter(|at| **at == of).count()
}

#[test]
fn a_script_that_plays_has_three_lines_in_the_clips_ink() {
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        let none = slot(&theme, &clip(""), 103.0, 1.0);
        let drawn = slot(&theme, &clip(PLAYS), 103.0, 1.0);
        let ink = ink_on(&theme, draw::colour(LIVE_CLIP_PALETTE[0]));
        assert_eq!(count(&drawn, ink) - count(&none, ink), 9 + 9 + 6);
        assert_eq!(count(&drawn, theme.alert), count(&none, theme.alert));
        // Nothing but the mark's own room changes.
        for (a, b) in none.iter().zip(&drawn) {
            assert_eq!(a[..87], b[..87]);
        }
    }
}

#[test]
fn one_that_does_not_play_has_them_on_the_alert_colour() {
    for theme in [LIVE_DARK, LIVE_LIGHT] {
        for script in [SILENT, "lua\nplay()"] {
            let drawn = slot(&theme, &clip(script), 103.0, 1.0);
            // The square less its frame and its lines.
            assert_eq!(count(&drawn, theme.alert), 11 * 11 - 24, "{script}");
        }
    }
}

#[test]
fn a_clip_turned_off_keeps_its_mark() {
    for script in [PLAYS, SILENT] {
        let [mut with, mut without] = [clip(script), clip("")];
        (with.active, without.active) = (false, false);
        let drawn = slot(&LIVE_DARK, &with, 103.0, 1.0);
        assert_ne!(drawn, slot(&LIVE_DARK, &without, 103.0, 1.0), "{script}");
    }
}

#[test]
fn a_column_with_no_room_for_names_shows_none() {
    for scale in [1.0, 1.5, 2.0] {
        for script in [PLAYS, SILENT] {
            let bare = slot(&LIVE_DARK, &clip(""), 24.0, scale);
            let drawn = slot(&LIVE_DARK, &clip(script), 24.0, scale);
            assert_eq!(bare, drawn, "{script} at {scale}");
            let bare = slot(&LIVE_DARK, &clip(""), 64.0, scale);
            let drawn = slot(&LIVE_DARK, &clip(script), 64.0, scale);
            assert_ne!(bare, drawn, "{script} at {scale}");
        }
    }
}

#[test]
fn a_mark_follows_the_text_and_goes_with_the_clip() {
    let marks = Marks::default();
    assert_eq!(marks.of(&clip("")), None);
    assert_eq!(marks.of(&clip(PLAYS)), Some(Mark::Plays));
    assert_eq!(marks.of(&clip(SILENT)), Some(Mark::Silent));
    assert_eq!(marks.0.borrow().len(), 1);
    marks.keep(&crate::files::new_project());
    assert!(marks.0.borrow().is_empty());
}
