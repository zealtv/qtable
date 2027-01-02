//! The letters' own colours, and how little is asked for them.
use super::pictures::{lent, renderers, save, shot, theme_at};
use super::*;
use iced::{Color, font};
use std::cell::Cell;

const NONE: Modifiers = Modifiers::NONE;

thread_local! {
    static ASKED: Cell<usize> = const { Cell::new(0) };
}

/// Marks before the message, what stands in braces, and a comment.
pub(super) fn colour(line: &str, _: usize) -> Vec<(Range<usize>, u8)> {
    ASKED.set(ASKED.get() + 1);
    if line.starts_with("--") {
        return vec![(0..line.len(), 2)];
    }
    let marks = line.find('/').unwrap_or(line.len());
    let braces = line.find('{').zip(line.find('}'));
    let braces = braces.map(|(from, to)| (from..to + 1, 1));
    std::iter::once((0..marks, 0)).chain(braces).collect()
}

pub(super) fn inks(theme: &Theme) -> Vec<Ink> {
    let ink = |colour, weight| Ink { colour, weight };
    vec![
        ink(theme.pad_foreground, font::Weight::Semibold),
        ink(theme.value_ink, font::Weight::Normal),
        ink(theme.text_disabled, font::Weight::Normal),
    ]
}

/// How many lines were asked for since the last time.
pub(super) fn asked() -> usize {
    ASKED.replace(0)
}

#[test]
fn an_edit_colours_from_its_line_to_the_last_in_sight_and_a_frame_none() {
    let mut bench = Bench::typing(&"x..x  /kick 1\n".repeat(99), 0, 0);
    bench.coloured = true;
    asked();
    let redraw = Event::Window(window::Event::RedrawRequested(Instant::now()));
    bench.send(redraw.clone());
    assert_eq!(asked(), 12);
    bench.click(7, 3);
    bench.send(redraw.clone());
    assert_eq!(asked(), 0);
    bench.chord("x", NONE);
    assert_eq!(asked(), 5);
    bench.named(Named::ArrowLeft, NONE);
    bench.send(redraw.clone());
    assert_eq!(asked(), 0);
    // Scrolled down, the lines that come in and no others.
    let wheel = |y| {
        Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y },
        })
    };
    bench.send(wheel(-1.0));
    assert_eq!(asked(), 4);
    bench.send(wheel(1.0));
    assert_eq!(asked(), 0);
    // A line more, and one fewer.
    bench.named(Named::Enter, NONE);
    assert_eq!(asked(), 5);
    bench.named(Named::Backspace, NONE);
    assert_eq!(asked(), 5);
    bench.chord("z", Modifiers::COMMAND);
    assert_eq!(asked(), 5);
    // Where every line comes to open further in, all in sight, and once.
    bench.edge = 2;
    bench.send(redraw.clone());
    assert_eq!(asked(), 12);
    bench.send(redraw);
    assert_eq!(asked(), 0);
}

#[test]
fn each_part_is_in_its_ink_and_another_theme_s_inks_take_over() {
    for (name, mut renderer) in renderers() {
        let text = lent(super::pictures::SIX);
        let mut before = None;
        for light in [false, true] {
            let theme = theme_at(light, 2.0);
            let drawn = shot(&mut renderer, 2.0, theme, text, |page| {
                page.colour(colour, inks(&theme))
            });
            save(
                &drawn,
                &format!("colour-{name}-{}", if light { "light" } else { "dark" }),
            );
            // Somewhere in each part a pixel is its ink whole, or as near as a thin letter comes.
            let nearest = |line: usize, bytes: Range<usize>, ink: Color| {
                let scaled = |at: f32| (at * 2.0) as usize;
                let left = TALL_TEXT_GUTTER + TALL_TEXT_INSET;
                let columns = scaled(left + bytes.start as f32 * LETTER)
                    ..scaled(left + bytes.end as f32 * LETTER);
                let top = TALL_TEXT_INSET + line as f32 * TALL_TEXT_ROW;
                let [r, g, b, _] = ink.into_rgba8();
                (drawn[scaled(top)..scaled(top + TALL_TEXT_ROW)].iter())
                    .flat_map(|row| &row[columns.clone()])
                    .map(|pixel| {
                        (pixel.iter().zip([r, g, b]))
                            .map(|(a, b)| a.abs_diff(b))
                            .max()
                    })
                    .min()
                    .unwrap()
                    .unwrap()
            };
            for (line, bytes, ink) in [
                (0, 0..10, theme.pad_foreground),
                (0, 11..18, theme.control_foreground),
                (1, 16..21, theme.value_ink),
                (2, 0..9, theme.text_disabled),
            ] {
                let off = nearest(line, bytes.clone(), ink);
                assert!(
                    off < 40,
                    "{name} light {light}: {line} {bytes:?} is {off} off"
                );
            }
            assert!(
                before
                    .replace(drawn.clone())
                    .is_none_or(|before| before != drawn)
            );
        }
    }
}
