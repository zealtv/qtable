//! What is drawn, read back pixel by pixel on both renderers. With `QTABLE_PICTURES=<folder>` each picture is
//! written there as well, for the eye.
use super::*;
use crate::control::LIVE_LIGHT;
use crate::control::pixels::Pixels;
use crate::control::pixels::screen_tests::{card, shot_in_colour, software};
use iced::Color;
use std::path::Path;

pub(super) type Shot = Vec<Vec<[u8; 3]>>;

pub(super) const PAGE: Size = Size::new(360.0, 6.0 * TALL_TEXT_ROW + 2.0 * TALL_TEXT_INSET);
pub(super) const SIX: &str =
    "x..x x...  /kick 1\nx.x. x.x.  /hat {vel}\n-- a note\n\nx...  /snare 0.5\n..x.  /clap";

pub(super) fn renderers() -> Vec<(&'static str, Renderer)> {
    let card = card().map(|card| ("gpu", card));
    card.into_iter().chain([("software", software())]).collect()
}

pub(super) fn theme_at(light: bool, scale: f32) -> Theme {
    let mut theme = if light { LIVE_LIGHT } else { LIVE_DARK };
    theme.pixels = Pixels::of(scale, 1.0);
    theme
}

/// A picture of `text`, which has to outlast the widget that draws it.
pub(super) fn shot(
    renderer: &mut Renderer,
    scale: f32,
    theme: Theme,
    text: &'static TallText,
    with: impl FnOnce(TallEditor<'static, ()>) -> TallEditor<'static, ()>,
) -> Shot {
    let page = iced::widget::container(with(tall_text(theme, text)));
    let page = page.width(PAGE.width).height(PAGE.height);
    shot_in_colour(renderer, page, scale, PAGE, Vector::ZERO)
}

pub(super) fn lent(text: &str) -> &'static TallText {
    Box::leak(Box::new(TallText::new(text)))
}

pub(super) fn save(shot: &Shot, name: &str) {
    let Some(folder) = std::env::var_os("QTABLE_PICTURES") else {
        return;
    };
    let (width, height) = (shot[0].len() as u32, shot.len() as u32);
    let mut file = b"BM".to_vec();
    for word in [54 + width * height * 4, 0, 54, 40, width] {
        file.extend(word.to_le_bytes());
    }
    file.extend((-(height as i32)).to_le_bytes());
    file.extend([1, 0, 32, 0]);
    for word in [0, width * height * 4, 5669, 5669, 0, 0_u32] {
        file.extend(word.to_le_bytes());
    }
    file.extend(shot.iter().flatten().flat_map(|[r, g, b]| [*b, *g, *r, 0]));
    std::fs::write(Path::new(&folder).join(format!("{name}.bmp")), file).unwrap();
}

/// Whether `pixel` is `colour`, but for a rounding.
pub(super) fn is(pixel: [u8; 3], colour: Color) -> bool {
    let [r, g, b, _] = colour.into_rgba8();
    (pixel.iter().zip([r, g, b])).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// The pixel at a point of the page.
pub(super) fn at(shot: &Shot, scale: f32, x: f32, y: f32) -> [u8; 3] {
    shot[(y * scale) as usize][(x * scale) as usize]
}

/// The middle of a row, from the page's top.
fn row(line: usize) -> f32 {
    TALL_TEXT_INSET + (line as f32 + 0.5) * TALL_TEXT_ROW
}

#[test]
fn marks_stand_at_their_lines_and_leave_the_others_alone() {
    for (name, mut renderer) in renderers() {
        for light in [false, true] {
            for scale in [1.0, 2.0] {
                let theme = theme_at(light, scale);
                let text = lent(SIX);
                let plain = shot(&mut renderer, scale, theme, text, |page| page);
                let (edit, alert) = (theme.chosen_default, theme.alert_ink);
                let marked = shot(&mut renderer, scale, theme, text, |page| {
                    page.marks(vec![
                        Mark {
                            line: 1,
                            bar: Some(edit),
                            ..Default::default()
                        },
                        Mark {
                            line: 4,
                            bar: Some(edit),
                            outline: Some(alert),
                            under: Some((6..12, alert)),
                        },
                        Mark {
                            line: 99,
                            outline: Some(alert),
                            ..Default::default()
                        },
                    ])
                });
                let tag = format!(
                    "marks-{name}-{}-{scale}",
                    if light { "light" } else { "dark" }
                );
                save(&marked, &tag);
                let see = |x, y| at(&marked, scale, x, y);
                for line in [1, 4] {
                    for y in [-7.5, 0.0, 7.4] {
                        assert!(
                            is(see(0.5, row(line) + y), edit),
                            "{tag}: the bar of {line}"
                        );
                    }
                    assert!(is(see(2.5, row(line)), theme.field_background), "{tag}");
                }
                // The outline, on its four sides, and the word's line over it.
                let (left, right) = (TALL_TEXT_GUTTER + 0.5, PAGE.width - 0.5);
                for (x, y) in [(left, 0.0), (right, 0.0), (200.0, -7.5), (200.0, 7.5)] {
                    assert!(
                        is(see(x, row(4) + y), alert),
                        "{tag}: the outline at {x} {y}"
                    );
                }
                let word = TALL_TEXT_GUTTER + TALL_TEXT_INSET + 9.0 * LETTER;
                assert!(is(see(word, row(4) + 6.0), alert), "{tag}: the underline");
                // The number of the outlined line is in its ink, and nothing else has changed.
                let scaled = |at: f32| (at * scale) as usize;
                let number = scaled(3.0)..scaled(TALL_TEXT_GUTTER);
                let rows = |line| scaled(row(line) - 8.0)..scaled(row(line) + 8.0);
                let part = |shot: &Shot, line| -> Vec<_> {
                    (shot[rows(line)].iter())
                        .flat_map(|row| row[number.clone()].to_vec())
                        .collect()
                };
                assert_ne!(part(&plain, 4), part(&marked, 4), "{tag}");
                assert_eq!(part(&plain, 1), part(&marked, 1), "{tag}");
                for line in [0, 2, 3, 5] {
                    assert!(
                        plain[rows(line)] == marked[rows(line)],
                        "{tag}: line {line}"
                    );
                }
                // A line that isn't marked has a number, the empty one too.
                assert!(
                    part(&plain, 3)
                        .iter()
                        .any(|pixel| !is(*pixel, theme.field_background))
                );
            }
        }
    }
}

#[test]
fn numbers_follow_the_lines_and_stay_when_the_text_goes_sideways() {
    let mut renderer = software();
    let theme = theme_at(false, 2.0);
    let long = format!("{}\n", "x".repeat(200)).repeat(40);
    let text = lent(&long);
    let gutter = |shot: &Shot| -> Vec<_> {
        (shot.iter())
            .map(|row| row[..(TALL_TEXT_GUTTER * 2.0) as usize].to_vec())
            .collect()
    };
    let first = shot(&mut renderer, 2.0, theme, text, |page| page);
    text.hold().scroll_along(300.0);
    let along = shot(&mut renderer, 2.0, theme, text, |page| page);
    assert!(gutter(&first) == gutter(&along));
    text.hold().scroll(12);
    let down = shot(&mut renderer, 2.0, theme, text, |page| page);
    save(&down, "scrolled");
    assert!(gutter(&first) != gutter(&down));
}
