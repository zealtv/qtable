//! Lit parts: what they look like, and that they cost the text nothing.
use super::colour::{asked, colour, inks};
use super::pictures::{SIX, Shot, at, is, lent, renderers, save, shot, theme_at};
use super::*;
use crate::control::pixels::screen_tests::card;
use iced::Color;

/// A mark and a message on one line, half a message on another, a message alone.
fn some(ink: Option<Color>, wash: Option<Color>, level: f32) -> Vec<Lit> {
    [
        (0, 0..1),
        (0, 11..18),
        (1, 11..21),
        (4, 6..16),
        (80, 0..3),
        (5, 40..50),
        (3, 0..9),
    ]
    .map(|(line, bytes)| Lit {
        line,
        bytes,
        wash,
        ink,
        level,
    })
    .into()
}

/// How many pixels differ, and by how much at most.
fn off(a: &Shot, b: &Shot) -> (usize, u8) {
    let by = |(a, b): (&[u8; 3], &[u8; 3])| (0..3).map(|at| a[at].abs_diff(b[at])).max().unwrap();
    let all = (a.iter().flatten().zip(b.iter().flatten())).map(by);
    all.fold((0, 0), |(count, most), by| {
        (count + usize::from(by > 0), most.max(by))
    })
}

#[test]
fn letters_drawn_again_in_their_own_ink_change_no_pixel() {
    for (name, mut renderer) in renderers() {
        for (light, scale) in [(false, 2.0), (true, 2.0), (false, 1.0), (false, 1.5)] {
            let theme = theme_at(light, scale);
            let text = lent(SIX);
            // A selection and marks lie under some of it as well.
            text.hold().place(selected((0, 12), (1, 15)));
            let wash = Some(theme.row_tint());
            let mut of = |lit| {
                shot(&mut renderer, scale, theme, text, |page| {
                    let under = Some((6..12, theme.alert_ink));
                    let mark = Mark {
                        line: 4,
                        outline: Some(theme.alert_ink),
                        under,
                        bar: None,
                    };
                    page.colour(colour, inks(&theme)).marks(vec![mark]).lit(lit)
                })
            };
            let washed = of(some(None, wash, 1.0));
            // As near to nought as shows nothing, and drawn again all the same.
            let again = of(some(Some(theme.activity_ink), wash, 1e-6));
            let (count, most) = off(&washed, &again);
            // At odd scales the card's own rounding shows, faintly, in a letter's edge.
            assert!(
                count <= 6 && most <= 24,
                "{name} {light} {scale}: {count} by {most}"
            );
        }
    }
}

#[test]
fn lit_letters_turn_to_their_ink_by_their_level_and_the_wash_lies_under_them() {
    for (name, mut renderer) in renderers() {
        for light in [false, true] {
            let theme = theme_at(light, 2.0);
            let text = lent(SIX);
            let wash = theme.pad_hit;
            let mut of = |lit| {
                shot(&mut renderer, 2.0, theme, text, |page| {
                    page.colour(colour, inks(&theme)).lit(lit)
                })
            };
            let dark = of(vec![]);
            let [half, full] =
                [0.5, 1.0].map(|level| of(some(Some(theme.activity_ink), None, level)));
            save(
                &full,
                &format!("lit-{name}-{}", if light { "light" } else { "dark" }),
            );
            save(
                &half,
                &format!("half-lit-{name}-{}", if light { "light" } else { "dark" }),
            );
            assert!(
                off(&dark, &half).1 > 20 && off(&half, &full).1 > 20,
                "{name} {light}"
            );
            // Only the lit letters change.
            let row = |line: usize| {
                let top = TALL_TEXT_INSET + line as f32 * TALL_TEXT_ROW;
                (top * 2.0) as usize..((top + TALL_TEXT_ROW) * 2.0) as usize
            };
            for line in [2, 3, 5] {
                assert!(
                    dark[row(line)] == full[row(line)],
                    "{name} {light}: line {line}"
                );
            }
            let washed = of(some(None, Some(wash), 1.0));
            let x = |byte: usize| TALL_TEXT_GUTTER + TALL_TEXT_INSET + byte as f32 * LETTER;
            let y = TALL_TEXT_INSET + 4.0 * TALL_TEXT_ROW + 1.0;
            assert!(is(at(&washed, 2.0, x(8), y), wash), "{name} {light}");
            assert!(
                is(at(&washed, 2.0, x(4), y), theme.field_background),
                "{name} {light}"
            );
        }
    }
}

#[test]
fn lighting_asks_for_no_colour_and_no_layout() {
    let mut bench = Bench::typing(&"x..x  /kick 1\n".repeat(99), 0, 0);
    bench.coloured = true;
    bench.send(Event::Window(
        window::Event::RedrawRequested(Instant::now()),
    ));
    asked();
    let revision = bench.text.revision();
    let mut renderer = crate::grid::test_renderer();
    for step in 0..32 {
        let lit = |line| Lit {
            line,
            bytes: step % 4..step % 4 + 1,
            wash: Some(LIVE_DARK.row_tint()),
            ink: Some(LIVE_DARK.activity_ink),
            level: 1.0,
        };
        let page: TallEditor<'_, Said> = tall_text(LIVE_DARK, &bench.text)
            .colour(colour, inks(&LIVE_DARK))
            .lit((0..12).map(lit).collect());
        let mut page: Element<'_, Said> = page.into();
        bench.tree.diff(&page);
        let limits = layout::Limits::new(Size::ZERO, SIZE);
        let node = (page.as_widget_mut()).layout(&mut bench.tree, &renderer, &limits);
        page.as_widget().draw(
            &bench.tree,
            &mut renderer,
            &iced::Theme::Dark,
            &renderer::Style {
                text_color: Color::WHITE,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &Rectangle::with_size(SIZE),
        );
    }
    assert_eq!((asked(), bench.text.revision()), (0, revision));
}

/// Milliseconds a frame of forty lines, by how many parts are lit. By hand:
///
/// ```text
/// cargo test -p qtable-gui --features dev-hooks --release -- --ignored --nocapture what_a_lit_frame_costs
/// ```
///
/// wgpu 27 waits for a Mac's card in sleeps of 1 ms, which hide a smaller difference in one picture's time. So each
/// arm draws the same pictures of forty heights, which end at every point between two sleeps, and the means compare.
#[test]
#[ignore = "a measure"]
fn what_a_lit_frame_costs() {
    const SCALE: f32 = 2.0;
    const FRAMES: usize = 80;
    const TURNS: usize = 5;
    const ARMS: [(usize, bool); 5] = [(0, false), (32, false), (8, true), (16, true), (32, true)];
    let size = Size::new(880.0, 40.0 * TALL_TEXT_ROW + 2.0 * TALL_TEXT_INSET);
    let theme = theme_at(false, SCALE);
    let line = "x..x.x..x..x.x..  /voice/trigger 1 {vel} \"fig jam\"";
    let text = TallText::new(&vec![line; 40].join("\n"));
    // A card each: what one draws is kept from frame to frame, as in the app, whatever the others draw.
    let Some(mut cards) = ARMS.map(|_| card()).into_iter().collect::<Option<Vec<_>>>() else {
        return;
    };
    let median = |times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() - 1])
    };
    let mut drawing = ARMS.map(|_| vec![]);
    let mut over = ARMS.map(|_| vec![]);
    for turn in 0..=TURNS {
        let mut whole = ARMS.map(|_| 0.0);
        for frame in 0..FRAMES {
            for (arm, (count, turned)) in ARMS.into_iter().enumerate() {
                // A step every fourth frame, as a sixteenth at 120 is; the fade moves each frame.
                let (step, level) = (frame / 4, 1.0 - (frame % 4) as f32 / 4.0);
                let lit = (0..count).map(|n| {
                    let mark = (step + n) % 16;
                    Lit {
                        line: n,
                        bytes: if n % 2 == 0 {
                            mark..mark + 1
                        } else {
                            18..line.len()
                        },
                        wash: Some(theme.row_tint()),
                        ink: turned.then_some(theme.activity_ink),
                        level,
                    }
                });
                let renderer = &mut cards[arm];
                let started = Instant::now();
                let page = tall_text::<()>(theme, &text)
                    .colour(colour, inks(&theme))
                    .lit(lit.collect());
                let mut page: Element<'_, ()> = page.into();
                let mut tree = Tree::new(&page);
                let limits = layout::Limits::new(Size::ZERO, size);
                let node = page.as_widget_mut().layout(&mut tree, renderer, &limits);
                let all = Rectangle::with_size(size);
                renderer::Renderer::reset(renderer, all);
                page.as_widget().draw(
                    &tree,
                    renderer,
                    &iced::Theme::Dark,
                    &renderer::Style {
                        text_color: Color::WHITE,
                    },
                    Layout::new(&node),
                    mouse::Cursor::Unavailable,
                    &all,
                );
                let drawn = started.elapsed().as_secs_f64() * 1e3;
                let height = size.height * (1.0 + (frame % 40) as f32 / 80.0);
                let pixels = Size::new((size.width * SCALE) as u32, (height * SCALE) as u32);
                renderer::Headless::screenshot(renderer, pixels, SCALE, Color::BLACK);
                // The first turn warms the caches up.
                if turn > 0 {
                    drawing[arm].push(drawn);
                    whole[arm] += started.elapsed().as_secs_f64() * 1e3 / FRAMES as f64;
                }
            }
        }
        for arm in 0..ARMS.len() {
            over[arm].push(whole[arm] - whole[0]);
        }
    }
    for (arm, (count, turned)) in ARMS.into_iter().enumerate() {
        let (middle, most) = median(&mut drawing[arm]);
        let mut over = over[arm].split_off(1);
        let (more, worst) = median(&mut over);
        let how = if turned { "turned" } else { "washed" };
        println!(
            "{count:>2} {how}: building and drawing {middle:.3} at the middle, {most:.3} at most; whole frames {more:+.3} over none, {worst:+.3} in the worst turn"
        );
    }
}
