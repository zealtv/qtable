//! The menu's hook, the quiet page, the placeholder and the input method.
use super::pictures::{at, is, lent, renderers, save, shot, theme_at};
use super::*;
use iced::advanced::input_method::{Event as Forming, InputMethod, Preedit};

const NONE: Modifiers = Modifiers::NONE;

#[test]
fn a_right_press_asks_for_the_menu_and_keeps_a_selection_it_falls_on() {
    let right = || mouse::Event::ButtonPressed(mouse::Button::Right);
    let mut bench = Bench::new(THREE);
    bench.pointer = Bench::letter(1, 4);
    assert!(bench.mouse(right()));
    assert_eq!(bench.said, [Said::Taken, Said::Menu(bench.pointer)]);
    assert_eq!(bench.text.caret(), caret(1, 4));
    bench.press_at(0, 2);
    bench.move_to(Bench::letter(1, 8));
    bench.release();
    bench.said.clear();
    bench.pointer = Bench::letter(1, 2);
    bench.mouse(right());
    assert_eq!(bench.text.caret(), selected((0, 2), (1, 8)));
    assert_eq!(bench.said, [Said::Menu(bench.pointer)]);
    bench.pointer = Bench::letter(2, 3);
    bench.mouse(right());
    assert_eq!(bench.text.caret(), caret(2, 3));
    // Outside the page it is another's.
    bench.pointer = Point::new(5.0, 5.0);
    assert!(!bench.mouse(right()));
}

#[test]
fn a_quiet_page_takes_nothing_and_has_the_keys_when_it_speaks_again() {
    let mut bench = Bench::typing(THREE, 0, 2);
    bench.press_at(0, 8);
    bench.quiet = true;
    let before = (bench.text.text(), bench.text.caret());
    assert!(!bench.chord("x", NONE) && !bench.named(Named::Escape, NONE));
    bench.move_to(Bench::letter(1, 4));
    bench.click(2, 2);
    bench.pointer = Point::new(5.0, 5.0);
    bench.mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    assert_eq!((bench.text.text(), bench.text.caret()), before);
    bench.quiet = false;
    // The press before the menu drags no more.
    bench.move_to(Bench::letter(1, 4));
    assert_eq!(bench.text.caret(), before.1);
    assert!(bench.chord("y", NONE));
    assert_eq!(bench.text.line(0), "x..x  /kyick 1");
}

#[test]
fn a_placeholder_shows_while_there_is_no_text() {
    for (name, mut renderer) in renderers() {
        for light in [false, true] {
            let theme = theme_at(light, 2.0);
            let hint = "x... x...   /kick 1";
            let mut of = |text| {
                shot(&mut renderer, 2.0, theme, lent(text), |page| {
                    page.placeholder(hint)
                })
            };
            let [empty, blank, line] = ["", " ", "\n"].map(&mut of);
            save(
                &empty,
                &format!(
                    "placeholder-{name}-{}",
                    if light { "light" } else { "dark" }
                ),
            );
            let left = TALL_TEXT_GUTTER + TALL_TEXT_INSET;
            let inked = |shot: &super::pictures::Shot| {
                let row = (0..32).flat_map(|y| (0..272).map(move |x| (x, y)));
                row.filter(|(x, y)| {
                    let pixel = at(
                        shot,
                        2.0,
                        left + *x as f32 / 2.0,
                        TALL_TEXT_INSET + *y as f32 / 2.0,
                    );
                    !is(pixel, theme.field_background)
                })
                .count()
            };
            // No line is numbered until there is one: a number beside the words would make a script of them.
            let numbered = |shot: &super::pictures::Shot| {
                let gutter = shot
                    .iter()
                    .flat_map(|row| &row[..(TALL_TEXT_GUTTER * 2.0) as usize]);
                gutter
                    .filter(|pixel| !is(**pixel, theme.field_background))
                    .count()
            };
            assert_eq!(numbered(&empty), 0, "{name} {light}");
            assert!(
                numbered(&blank) > 0 && numbered(&line) > numbered(&blank),
                "{name} {light}"
            );
            assert!(inked(&empty) > 200, "{name} {light}");
            assert_eq!((inked(&blank), inked(&line)), (0, 0), "{name} {light}");
        }
    }
}

impl Bench {
    fn forms(&mut self, event: Forming) -> bool {
        self.send(Event::InputMethod(event))
    }

    /// What the page asks of the input method as it is drawn.
    fn asks(&mut self) -> InputMethod {
        let text = std::mem::replace(&mut self.text, TallText::new(""));
        let mut page = self.page(&text);
        self.tree.diff(&page);
        let renderer = crate::grid::test_renderer();
        let limits = layout::Limits::new(Size::ZERO, self.size);
        let node = (page.as_widget_mut()).layout(&mut self.tree, &renderer, &limits);
        let mut shell = Shell::new(&mut self.said);
        page.as_widget_mut().update(
            &mut self.tree,
            &Event::Window(window::Event::RedrawRequested(Instant::now())),
            Layout::with_offset(AT, &node),
            mouse::Cursor::Unavailable,
            &renderer,
            &mut self.board,
            &mut shell,
            &WINDOW,
        );
        let asked = shell.input_method().clone();
        drop(page);
        self.text = text;
        asked
    }
}

#[test]
fn an_accent_forms_beside_the_caret_and_goes_in_as_typing() {
    let mut bench = Bench::new("caf\nx");
    assert!(!bench.forms(Forming::Commit("lost".into())));
    assert_eq!(bench.asks(), InputMethod::Disabled);
    bench.click(0, 3);
    bench.forms(Forming::Opened);
    assert!(bench.forms(Forming::Preedit("´".into(), Some(0..2))));
    assert_eq!(
        bench.text.text(),
        "caf\nx",
        "nothing goes in before it is done"
    );
    let InputMethod::Enabled {
        cursor, preedit, ..
    } = bench.asks()
    else {
        panic!("the input method is off");
    };
    let letter = Bench::letter(0, 3);
    assert!(
        (cursor.x - letter.x).abs() < 2.0 && cursor.y < letter.y,
        "{cursor:?}"
    );
    assert!(cursor.y + cursor.height > letter.y);
    assert_eq!(
        preedit.map(|Preedit { content, .. }| content),
        Some("´".into())
    );
    bench.said.clear();
    bench.forms(Forming::Commit("é".into()));
    bench.chord("s", NONE);
    assert_eq!(bench.text.line(0), "cafés");
    assert_eq!(bench.said, [Said::Changed, Said::Changed]);
    bench.undo();
    assert_eq!(bench.text.line(0), "caf");
    // Given up with the keys.
    bench.forms(Forming::Preedit("´".into(), None));
    bench.named(Named::Escape, NONE);
    assert_eq!(bench.asks(), InputMethod::Disabled);
}
