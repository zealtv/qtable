//! Texts nobody would type on purpose, and lit parts that name no whole letter. What is drawn of them may be in the
//! wrong place; it may not take the app down.
use super::colour::{colour, inks};
use super::pictures::{lent, renderers, save, shot, theme_at};
use super::*;
use crate::control::pixels::screen_tests::software;

const NONE: Modifiers = Modifiers::NONE;

fn lit(line: usize, bytes: Range<usize>) -> Lit {
    Lit {
        line,
        bytes,
        wash: Some(LIVE_DARK.row_tint()),
        ink: Some(LIVE_DARK.activity_ink),
        level: 1.0,
    }
}

#[test]
fn letters_that_run_right_to_left_light() {
    for ((on, mut renderer), scale) in renderers().into_iter().zip([2.0, 1.5]) {
        for (name, line) in [
            ("hebrew", "x...  /שלום 1"),
            ("arabic", "x...  /مرحبا 1"),
            ("hebrew-latin", "x.x.  /say \"שלום abc עולם\" {vel} 0.5"),
            ("arabic-latin", "x.x.  /say \"abc مرحبا 12 def\" {vel}"),
            ("first", "שלום  /kick 1"),
            ("tall", "x.x.  /say \"abc 漢字 \u{1f469}\" {vel} 0.5"),
        ] {
            let theme = theme_at(false, scale);
            let text = lent(line);
            let mut of = |lit| {
                shot(&mut renderer, scale, theme, text, |page| {
                    page.colour(colour, inks(&theme)).lit(lit)
                })
            };
            let all = of(vec![lit(0, 0..line.len())]);
            save(&all, &format!("{name}-{on}"));
            // As near to nought as shows nothing: every letter is drawn again where it was.
            let dark = Lit {
                ink: None,
                ..lit(0, 0..line.len())
            };
            let again = Lit {
                level: 1e-6,
                ..lit(0, 0..line.len())
            };
            let (washed, again) = (of(vec![dark]), of(vec![again]));
            save(&again, &format!("{name}-{on}-again"));
            let off = (washed.iter().flatten())
                .zip(again.iter().flatten())
                .filter(|(a, b)| a != b)
                .count();
            // A letter may be rounded the other way; none may stand elsewhere.
            assert!(off < 20, "{name}, {on}: {off} pixels differ");
            // Each letter's bytes alone, and every part from there on.
            for (from, _) in line.char_indices() {
                of(vec![
                    lit(0, from..from + 1),
                    lit(0, from..line.len()),
                    lit(0, 0..from),
                ]);
            }
        }
    }
}

/// Numbers in a row that is the same each time.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as usize % sides
    }
    /// A few letters of any kind: plain, right to left, joined, combining, wide, unseen, and any at all.
    fn text(&mut self, most: usize) -> String {
        const PIECES: [&str; 24] = [
            "x..x",
            "  /kick 1",
            "{vel}",
            "\n",
            "\r",
            "\r\n",
            "\n\r",
            "\t",
            "שלום",
            "مرحبا",
            "لا",
            "e\u{301}",
            "\u{301}",
            "\u{1f469}\u{200d}\u{1f680}",
            "🇦🇺",
            "\u{202e}",
            "\u{2066}",
            "\u{2028}",
            "\u{2029}",
            "\u{85}",
            "\u{feff}",
            "漢字",
            "क्षि",
            "\u{b}",
        ];
        let count = self.roll(most + 1);
        (0..count)
            .map(|_| match self.roll(4) {
                0 => char::from_u32(self.roll(0x11_0000) as u32)
                    .unwrap_or('?')
                    .to_string(),
                _ => PIECES[self.roll(PIECES.len())].to_owned(),
            })
            .collect()
    }
}

#[test]
fn no_text_no_lit_part_and_no_key_takes_it_down() {
    let mut renderer = software();
    // Each takes seconds, in looking for a font for every odd letter. QTABLE_SEEDS=24 is a long run.
    let seeds = std::env::var("QTABLE_SEEDS").map_or(3, |seeds| seeds.parse().unwrap());
    for seed in 1..=seeds {
        let mut dice = Dice(seed * 7919);
        let start = dice.text(30);
        let mut bench = Bench::typing(&start, dice.roll(12), dice.roll(20));
        bench.coloured = true;
        bench.offers = true;
        let start = bench.text.text();
        for _ in 0..60 {
            let held = [NONE, Modifiers::SHIFT][dice.roll(2)];
            let word = if cfg!(target_os = "macos") {
                Modifiers::ALT
            } else {
                Modifiers::CTRL
            };
            let point = Bench::letter(dice.roll(14), dice.roll(60));
            match dice.roll(12) {
                0..3 => {
                    bench.board.0 = Some(dice.text(6));
                    bench.chord("v", Modifiers::COMMAND);
                }
                3 => _ = bench.chord("x", Modifiers::COMMAND),
                4 => {
                    _ = bench.named(
                        [Named::Backspace, Named::Delete][dice.roll(2)],
                        [NONE, word][dice.roll(2)],
                    )
                }
                5 => _ = bench.named([Named::Tab, Named::Enter][dice.roll(2)], held),
                6 | 7 => {
                    let ways = [
                        Named::ArrowLeft,
                        Named::ArrowRight,
                        Named::ArrowUp,
                        Named::ArrowDown,
                        Named::Home,
                        Named::End,
                        Named::PageUp,
                        Named::PageDown,
                    ];
                    let by = [NONE, word][dice.roll(2)];
                    bench.named(ways[dice.roll(ways.len())], held | by);
                }
                8 => bench.click(dice.roll(13), dice.roll(60)),
                9 => {
                    bench.press_at(dice.roll(13), dice.roll(60));
                    bench.press_again();
                    bench.move_to(point);
                    bench.release();
                }
                10 => _ = bench.chord("z", Modifiers::COMMAND),
                _ => {
                    let letter = dice.text(1);
                    bench.key(Key::Character("a".into()), NONE, Some(&letter));
                }
            }
            bench.draws(&mut renderer, &mut dice);
        }
        while bench.text.undo() {}
        assert_eq!(bench.text.text(), start, "seed {seed}");
    }
}

impl Bench {
    /// Draws the page with parts lit and marked anywhere: inside letters, past the end, and back to front.
    fn draws(&mut self, renderer: &mut Renderer, dice: &mut Dice) {
        let theme = theme_at(false, 1.0);
        let lines = self.text.line_count();
        let mut bytes = || {
            let (a, b) = (dice.roll(50), dice.roll(50));
            (
                dice.roll(lines + 2),
                if dice.roll(3) == 0 {
                    a..b
                } else {
                    a.min(b)..a.max(b)
                },
            )
        };
        let parts: Vec<_> = (0..12)
            .map(|_| bytes())
            .map(|(line, bytes)| lit(line, bytes))
            .collect();
        let (line, under) = bytes();
        let ink = theme.alert_ink;
        let mark = Mark {
            line,
            bar: Some(ink),
            outline: Some(ink),
            under: Some((under, ink)),
        };
        let page: TallEditor<'_, ()> = tall_text(theme, &self.text)
            .colour(colour, inks(&theme))
            .marks(vec![mark])
            .placeholder("שלום  /kick 1")
            .lit(parts);
        let mut page: Element<'_, ()> = page.into();
        let mut tree = Tree::new(&page);
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = (page.as_widget_mut()).layout(&mut tree, renderer, &limits);
        let all = Rectangle::with_size(self.size);
        renderer::Renderer::reset(renderer, all);
        page.as_widget().draw(
            &tree,
            renderer,
            &iced::Theme::Dark,
            &renderer::Style {
                text_color: theme.control_foreground,
            },
            Layout::new(&node),
            mouse::Cursor::Unavailable,
            &all,
        );
        let size = Size::new(self.size.width as u32, self.size.height as u32);
        renderer::Headless::screenshot(renderer, size, 1.0, theme.field_background);
    }
}

#[test]
fn whatever_ends_a_paragraph_ends_a_line() {
    // Two ways of running in one line of the text take cosmic-text down.
    for end in [
        "\u{2029}", "\u{85}", "\u{1c}", "\u{1d}", "\u{1e}", "\r", "\r\n",
    ] {
        let text = TallText::new(&format!("x{end}שלום"));
        assert_eq!(text.text(), "x\nשלום", "{end:?}");
    }
}

#[test]
fn chinese_letters_are_as_wide_as_they_are_tall() {
    // A Mac's own fonts have them, and one of those gives them no width that can be drawn (`held::leave_out`).
    let text = TallText::new("漢字 x");
    let held = text.held();
    let wide = held.x_of(0, "漢".len());
    assert!((6.0..=14.0).contains(&wide), "{wide}");
    assert!(held.x_of(0, usize::MAX) < 50.0);
}
