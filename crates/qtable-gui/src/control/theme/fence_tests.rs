//! Holds the rule that every colour comes from the theme a widget is handed: outside `control/theme.rs`, the
//! app's code names a built-in theme, or writes a colour of its own, only where the allow list below says.
use std::path::{Path, PathBuf};

/// Where the app may do either: the file, the text of the line, and why.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "control.rs",
        "pub(crate) use theme::{LIVE_DARK, LIVE_LIGHT, Theme};",
        "the names as the start, the setting and the tests import them",
    ),
    (
        "app.rs",
        "theme: crate::control::LIVE_DARK,",
        "the theme the app starts in",
    ),
    (
        "theme_setting.rs",
        "Self::Dark => crate::control::LIVE_DARK,",
        "what the setting stands for",
    ),
    (
        "theme_setting.rs",
        "Self::Light => crate::control::LIVE_LIGHT,",
        "what the setting stands for",
    ),
    (
        "outputs.rs",
        "Color::from_rgb8(colour.red, colour.green, colour.blue)",
        "a colour of the project's, the same in every theme",
    ),
    (
        "inspector/clip_panels.rs",
        "let mut field = (style::field_style(theme, invalid))(&iced::Theme::Dark, status);",
        "a style that reads no theme of iced's",
    ),
];

/// Whether `line` writes a colour: one named or given in numbers, one built field by field, an alpha set by
/// hand, or a theme of iced's own. `Color::TRANSPARENT` is no colour. To change one the theme gave, use
/// `faded`, `shade`, `tint` or `blend` of `control/theme.rs`.
fn writes_a_colour(line: &str) -> bool {
    let built = line.match_indices("Color {").any(|(at, found)| {
        let after = &line[at + found.len()..];
        if !(after.is_empty() || after.starts_with(' ')) {
            return false;
        }
        let before = line[..at].trim_end_matches("iced::").trim_end();
        !before.ends_with("->") && !before.ends_with(|c: char| c.is_alphanumeric() || c == '_')
    });
    let named = [
        "Color::from_",
        "Color::WHITE",
        "Color::BLACK",
        "color!(",
        ".a = ",
        "Theme::Dark",
        "Theme::Light",
    ];
    built || named.iter().any(|name| line.contains(name))
}

/// A file the app itself never runs: tests, their helpers and the off-screen pictures.
fn is_test_file(path: &Path) -> bool {
    path.iter().any(|part| {
        let part = part.to_str().unwrap().trim_end_matches(".rs");
        part.ends_with("tests") || part.starts_with("test_") || part == "theme_pictures"
    })
}

/// The numbered lines of `source` that the app runs: no comments, and no item marked for tests. An item
/// ends at the first line as far in as its attribute that closes it, as `cargo fmt` lays it out.
fn app_lines(source: &str) -> Vec<(usize, &str)> {
    let mut kept = vec![];
    let mut skipping = None;
    for (at, line) in source.lines().enumerate() {
        let text = line.trim();
        let indent = line.len() - line.trim_start().len();
        if let Some(from) = skipping {
            if indent == from && !text.starts_with("#[") && text.ends_with([';', ',', '}']) {
                skipping = None;
            }
        } else if text.starts_with("#[cfg(test)]") || text.starts_with("#[cfg(any(test,") {
            skipping = Some(indent);
        } else if !text.starts_with("//") {
            kept.push((at + 1, text));
        }
    }
    kept
}

fn rust_files(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

/// Every file the app runs, by its path under `src`, with what it says.
fn app_files() -> Vec<(PathBuf, String)> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    rust_files(&src, &mut files);
    files.sort();
    let named = files.into_iter().filter_map(|file| {
        let path = file.strip_prefix(&src).unwrap().to_owned();
        let source = (!is_test_file(&path)).then(|| std::fs::read_to_string(&file).unwrap());
        source.map(|source| (path, source))
    });
    named.collect()
}

/// The constants of `control/theme.rs` that hold a whole theme, so a new one is refused elsewhere too.
fn built_in_themes(source: &str) -> Vec<&str> {
    let consts = source.lines().filter_map(|line| {
        let (_, rest) = line.split_once("const ")?;
        rest.split_once(": Theme =").map(|(name, _)| name)
    });
    consts.collect()
}

#[test]
fn every_colour_comes_from_the_theme_a_widget_is_handed() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let theme = Path::new("control/theme.rs");
    let themes = std::fs::read_to_string(src.join(theme)).unwrap();
    let names = built_in_themes(&themes);
    assert!(names.contains(&"LIVE_DARK"), "{names:?}");
    let mut unused: Vec<_> = ALLOWED.iter().collect();
    let mut refused = vec![];
    for (path, source) in app_files() {
        if path == theme {
            continue;
        }
        for (number, line) in app_lines(&source) {
            if !names.iter().any(|name| line.contains(name)) && !writes_a_colour(line) {
                continue;
            }
            let of_line =
                |(file, text, _): &(&str, &str, &str)| path == Path::new(file) && line == *text;
            if ALLOWED.iter().any(of_line) {
                unused.retain(|entry| !of_line(entry));
            } else {
                refused.push(format!("{}:{number}: {line}", path.display()));
            }
        }
    }
    assert!(
        refused.is_empty(),
        "these name a built-in theme or write a colour; take it from the theme the caller has:\n{}",
        refused.join("\n")
    );
    assert!(
        unused.is_empty(),
        "these allowed places are gone; drop them from the list: {unused:?}"
    );
}

#[test]
fn the_check_reads_what_the_app_runs_and_nothing_else() {
    let source = "\
use a;
// LIVE_DARK in a comment
fn app() {
    #[cfg(test)]
    let only = tests(
        1,
    );
    draw();
}
#[cfg(any(test, feature = \"dev-hooks\"))]
#[allow(dead_code)]
fn hook(
    a: u8,
) {
    body();
}
#[cfg(test)]
mod tests;
fn last() {}
";
    let kept: Vec<_> = app_lines(source).into_iter().map(|(_, l)| l).collect();
    assert_eq!(
        kept,
        ["use a;", "fn app() {", "draw();", "}", "fn last() {}"]
    );
    for line in [
        "let a = Color::from_rgb8(1, 2, 3);",
        "color: iced::Color { a: 0.5, ..ink },",
        "Color {",
        "veil.a = 0.55;",
        "&iced::Theme::Dark,",
    ] {
        assert!(writes_a_colour(line), "{line}");
    }
    for line in [
        "fn ink(theme: &Theme) -> iced::Color {",
        "pub colour: Color,",
        "border: Border { color: theme.alert, ..x },",
        "background: Color::TRANSPARENT,",
        "OscType::Color(v) => format!(\"Color {v}\"),",
        "faded(ink, HOLD_ALPHA)",
    ] {
        assert!(!writes_a_colour(line), "{line}");
    }
    assert!(is_test_file(Path::new("grid/cache/tests.rs")));
    assert!(is_test_file(Path::new("theme_pictures/scenes.rs")));
    assert!(!is_test_file(Path::new("grid/draw.rs")));
}

/// The lines of `source` that draw a line past `control::pixels`, which puts it on whole pixels at a zoom
/// between whole steps: a canvas, a frame or a cache of iced's own, a scrollable that `viewport::scrolled` has
/// no hand in, and a border's width (`unfitted_widths`).
fn unfitted(source: &str) -> Vec<(usize, &str)> {
    let mut found = unfitted_widths(source);
    for (number, line) in app_lines(source) {
        let canvas = (line.split_once("canvas::")).is_some_and(|(_, rest)| {
            let mut words = rest.split(|c: char| !c.is_alphanumeric());
            words.any(|word| ["Canvas", "Frame", "Cache"].contains(&word))
        });
        let scrolls = line.match_indices("scrollable(").any(|(at, call)| {
            let before = &line[..at];
            !before.ends_with(['.', '_'])
                && !before.ends_with("fn ")
                && !line[at + call.len()..].starts_with("shown)")
        });
        if canvas || scrolls || line.contains("widget::canvas(") {
            found.push((number, line));
        }
    }
    found.sort_unstable();
    found
}

/// The lines of `source` that give a border a width which is neither `0.0` nor a call of `pixels.line`: a
/// number, a constant or a name for either says nothing of the pixels.
fn unfitted_widths(source: &str) -> Vec<(usize, &str)> {
    let lines = app_lines(source);
    let mut found = vec![];
    for (at, (number, line)) in lines.iter().enumerate() {
        if let Some((_, width)) = line.split_once("border.width = ")
            && !is_fitted(width.trim_end_matches(';'))
        {
            found.push((*number, *line));
        }
        for (from, border) in line.match_indices("Border {") {
            // Its text, each line with a mark at its end that says which it was.
            let mut text = line[from + border.len()..].to_owned();
            for (_, line) in &lines[at + 1..] {
                text += "\n";
                text += line;
            }
            for (field, down) in fields(&text) {
                let width = match field.split_once(':') {
                    Some((name, value)) => (name.trim() == "width").then_some(value),
                    None => (field == "width").then_some(field),
                };
                if width.is_some_and(|width| !is_fitted(width)) {
                    found.push(lines[at + down]);
                }
            }
        }
    }
    found
}

/// The fields of the struct whose text, after its opening brace, is `text`, each with how many lines down it
/// starts.
fn fields(text: &str) -> Vec<(&str, usize)> {
    let (mut depth, mut from) = (0, 0);
    let mut found = vec![];
    for (at, c) in text.char_indices() {
        let ends = depth == 0 && matches!(c, ',' | '}');
        if ends {
            let field = &text[from..at];
            let lead = field.len() - field.trim_start().len();
            let down = text[..from + lead].matches('\n').count();
            found.push((field.trim(), down));
            from = at + 1;
        }
        match c {
            '}' if ends => break,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    found
}

/// Whether a border's width is none, or all of it is a call of `pixels.line`, in each arm if it is a choice.
fn is_fitted(width: &str) -> bool {
    let width = width.trim();
    if let Some(choice) = width.strip_prefix("if ") {
        let arms = choice.split_once('{').and_then(|(_, rest)| {
            let (yes, no) = rest.split_once("} else {")?;
            Some((yes, no.strip_suffix('}')?))
        });
        return arms.is_some_and(|(yes, no)| is_fitted(yes) && is_fitted(no));
    }
    let Some((of, points)) = width.split_once("pixels.line(") else {
        return width == "0.0";
    };
    let mut depth = 1;
    let closes = points.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    });
    of.chars().all(|c| c.is_alphanumeric() || "_.".contains(c)) && closes == Some(points.len() - 1)
}

#[test]
fn every_line_is_drawn_by_way_of_the_helper_that_fits_it_to_pixels() {
    let helpers = ["control/pixels.rs", "control/viewport.rs"].map(Path::new);
    let refused: Vec<_> = (app_files().iter())
        .filter(|(path, _)| !helpers.contains(&path.as_path()))
        .flat_map(|(path, source)| {
            let lines = unfitted(source).into_iter();
            lines.map(|(number, line)| format!("{}:{number}: {line}", path.display()))
        })
        .collect();
    assert!(
        refused.is_empty(),
        "these come out soft or uneven at 75 or 125 %; draw them through `control::pixels`, scroll them \
         through `viewport::scrolled`, and take a border's width from `theme.pixels.line`:\n{}",
        refused.join("\n")
    );
    let past = "\
use iced::widget::canvas::{self, Frame};
let list = scrollable(rows);
border: Border {
    width: 1.0,
},
border: iced::Border {
    color: if lit {
        ink
    } else {
        frame
    },
    width: crate::style::detail::REGION_FRAME,
},
border: Border { color, width, radius },
border: Border {
    width: theme.mark().map_or(0.0, |_| 1.0),
},
border: Border {
    width: if chosen {
        theme.pixels.line(2.0)
    } else {
        EDGE
    },
},
border: Border { width: theme.pixels.line(1.0) + 0.5, ..frame },
field.border.width = 1.0;
";
    let caught: Vec<_> = unfitted(past)
        .into_iter()
        .map(|(number, _)| number)
        .collect();
    assert_eq!(caught, [1, 2, 4, 12, 14, 16, 19, 25, 26]);
    let through = "\
use iced::widget::canvas::{self, Path};
let list = scrolled(pixels, rows, |shown| scrollable(shown).height(9));
border: Border {
    width: theme.pixels.line(1.0),
},
border: Border {
    color: ink,
    width: if chosen {
        theme.pixels.line(EDGE)
    } else {
        0.0
    },
    ..Default::default()
},
border: Border { width: pixels.line(if lit { 2.0 } else { 1.0 }), ..frame },
field.border.width = 0.0;
fn border(theme: &Theme) -> Border {
let size = Size {
    width: 1.0,
};
";
    assert_eq!(unfitted(through), []);
}
