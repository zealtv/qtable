//! `docs/scripts.md`: every example in it reads, and those it makes a claim of play so.
use super::*;
use qtable_engine::script::reference::{self, Group};

fn page() -> String {
    doc("scripts")
}

fn doc(name: &str) -> String {
    let docs = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs");
    std::fs::read_to_string(format!("{docs}/{name}.md")).unwrap()
}

/// All that stands in code in a page, in its words and in its fences, a line for each. A run of spaces counts as one.
fn code(page: &str) -> Vec<String> {
    let mut all = Vec::new();
    let mut fenced = false;
    for line in page.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if fenced {
            all.push(line.to_owned());
        } else {
            all.extend(line.split('`').skip(1).step_by(2).map(str::to_owned));
        }
    }
    let one = |text: String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    all.into_iter().map(one).collect()
}

/// The fenced texts, each with the line of the page it opens on, without the space that sets it in under a list.
fn examples(page: &str) -> Vec<(usize, String)> {
    let (mut all, mut open) = (Vec::new(), None::<(usize, usize, String)>);
    for (at, line) in page.lines().enumerate() {
        let fence = line.trim_start().starts_with("```");
        match &mut open {
            Some(_) if fence => {
                let (from, _, text) = open.take().unwrap();
                all.push((from, text));
            }
            Some((_, set_in, text)) => {
                *text += line.get(*set_in..).unwrap_or("");
                text.push('\n');
            }
            None if fence => {
                open = Some((at + 1, line.len() - line.trim_start().len(), String::new()))
            }
            None => {}
        }
    }
    assert!(open.is_none(), "a fence is never closed");
    all
}

/// The one example that holds `line`.
pub(super) fn example(line: &str) -> String {
    let all = examples(&page()).into_iter();
    let mut found = all.filter(|(_, text)| text.lines().any(|held| held == line));
    let (_, text) = found
        .next()
        .unwrap_or_else(|| panic!("the guide has no {line:?}"));
    assert!(found.next().is_none(), "the guide has {line:?} twice");
    text
}

#[test]
fn every_example_reads_and_plays() {
    let all = examples(&page());
    let fences = page().matches("```").count();
    assert!(
        all.len() > 12 && all.len() * 2 == fences,
        "{} examples",
        all.len()
    );
    for (at, text) in all {
        let program = read(&text).unwrap_or_else(|m| panic!("docs/scripts.md:{at}\n{text}{m:?}"));
        assert!(
            program.notices().is_empty(),
            "docs/scripts.md:{at}: {:?}",
            program.notices()
        );
        assert!(
            !play(&text, 16).is_empty(),
            "docs/scripts.md:{at} sends nothing"
        );
    }
}

/// The words the guide says can't name a row are refused as names, where another word in their place reads.
#[test]
fn the_words_it_lists_name_no_row() {
    let named = |name: &str| read(&format!("x /a\n{name} = x.x.\n{name} /b"));
    let page = page();
    let list = page
        .lines()
        .find_map(|line| line.strip_prefix("Nor can it be a word that rows or messages use: "))
        .expect("the list");
    let words: Vec<_> = list.split('`').skip(1).step_by(2).collect();
    assert_eq!(words.len(), 23);
    for word in words {
        assert!(named(word).is_err(), "{word}");
    }
    for word in ["verse", "part1"] {
        assert!(named(word).is_ok(), "{word}");
    }
}

/// What stands in code between the words, row by row, and reads as a row or a `control` line.
#[test]
fn what_the_tables_show_reads() {
    let page = page();
    // Each spelling of each mark and word of the reference stands in the guide, and reads.
    for entry in reference::all()
        .iter()
        .filter(|entry| matches!(entry.group, Group::Marks | Group::Words))
    {
        for form in entry.form.split("  ") {
            if matches!(form, "(x x)" | "x*5" | "beat") {
                // Shown in examples and not in a table.
                assert!(page.contains(form), "{form}");
                continue;
            }
            assert!(page.contains(&format!("`{form}`")), "{form}");
            let read = match form {
                "over changes" => read("changes = Dm7\nx over changes /a"),
                _ => read(&format!("x {form} /a")),
            };
            assert_eq!(read.is_ok(), entry.places.script, "{form}");
        }
    }
    for more in ["bb3", "e.534", "in 1/2", "in 2.5"] {
        assert!(page.contains(&format!("`{more}`")), "{more}");
    }
    let controls: Vec<_> = page
        .lines()
        .filter_map(|line| line.strip_prefix("| `control ")?.split('`').next())
        .collect();
    assert_eq!(controls.len(), 5);
    for control in controls {
        assert!(read(&format!("control {control}")).is_ok(), "{control}");
    }
    for scale in reference::scales() {
        assert!(page.contains(&format!("`{scale}`")), "{scale}");
        assert!(
            read(&format!("key d {scale}\n1 /a {{hit.note}}")).is_ok(),
            "{scale}"
        );
    }
    for chord in reference::chords() {
        assert!(page.contains(&format!("`{chord}`")), "{chord}");
        assert!(
            read(&format!("C{chord} /a {{hit.note}}")).is_ok(),
            "{chord}"
        );
    }
    for name in ["a", "b", "A", "B", "on", "after", "voice"] {
        assert!(read(&format!("{name} = x x\n{name} /a")).is_err(), "{name}");
    }
    for name in ["verse", "part1"] {
        assert!(read(&format!("{name} = x x\n{name} /a")).is_ok(), "{name}");
    }
}

#[test]
fn the_first_beat() {
    let all = play(&example("-- a first beat"), 4);
    assert_eq!(beats(&all, "/kick 1"), [0.0, 1.0, 2.0, 3.0]);
    assert_eq!(beats(&all, "/snare 1"), [1.0, 3.0]);
    assert_eq!(
        beats(&all, "/hat 0.5"),
        [0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.25, 3.5, 3.75]
    );
    assert_eq!(beats(&all, "/bell 1"), [0.0]);
}

#[test]
fn what_a_hit_says() {
    let all = play(&example("Xoxo   in 2                 /hat {hit.level}"), 4);
    assert_eq!(firsts(&all, "/hat")[..4], [1.0, 0.3, 0.7, 0.3]);
    // Half a beat is 250 ms at 120 BPM, and the held notes last twice that.
    let notes: Vec<_> = all
        .iter()
        .filter(|(_, text)| text.starts_with("/note"))
        .collect();
    assert_eq!(*notes[0], (0.0, "/note 62 250.0".to_owned()));
    assert_eq!(*notes[2], (1.0, "/note 69 500.0".to_owned()));
    assert_eq!(*notes[5], (3.0, "/note 64 500.0".to_owned()));
    let counted = play("x x x /a {hit.n}", 8);
    assert_eq!(firsts(&counted, "/a"), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0]);
}

#[test]
fn a_row_sends_all_its_messages() {
    let all = play(&example("x . x ."), 4);
    let one = ["/light 1", "/smoke 0.2"];
    let wanted = [0.0, 2.0]
        .into_iter()
        .flat_map(|beat| one.map(|text| (beat, text.to_owned())));
    assert!(all.iter().cloned().eq(wanted), "{all:?}");
}

#[test]
fn rows_go_round_at_their_own_lengths() {
    let all = play(&example("x . .   in 3          /bell 1"), 12);
    assert_eq!(beats(&all, "/bell"), [0.0, 3.0, 6.0, 9.0]);
    assert_eq!(
        beats(&all, "/kick"),
        (0..12).map(f64::from).collect::<Vec<_>>()
    );
    assert_eq!(beats(&all, "/note")[..4], [0.0, 2.0, 4.0, 6.0]);
}

#[test]
fn words_after_the_message_are_sent() {
    let program = read("x /fade in 4").unwrap();
    assert_eq!(program.notices().len(), 1);
    assert_eq!(play("x /fade in 4", 4), [(0.0, "/fade in 4".to_owned())]);
}

#[test]
fn swing_moves_every_second_step() {
    let hats = beats(
        &play(&example("xxxxxxxx   in 4   swing 1/3   /hat 1"), 4),
        "/hat",
    );
    for (at, beat) in hats.iter().enumerate() {
        let wanted = (at / 2) as f64 + if at % 2 == 1 { 2.0 / 3.0 } else { 0.0 };
        assert!((beat - wanted).abs() < 0.001, "{hats:?}");
    }
}

#[test]
fn a_named_row_fills_a_step() {
    let snares = beats(&play(&example("beat = .... x... .... x..."), 16), "/snare");
    assert_eq!(snares[..6], [1.0, 3.0, 5.0, 7.0, 9.0, 11.0]);
    assert_eq!(snares[6..], [13.0, 14.5, 15.0, 15.25, 15.5, 15.75]);
}

#[test]
fn brackets_and_counts_share_a_step() {
    let all = play(&example("x (x x) x (x x x)   in 4   /wood 1"), 4);
    let wanted = [0.0, 1.0, 1.5, 2.0, 3.0, 3.0 + 1.0 / 3.0, 3.0 + 2.0 / 3.0];
    let wood = beats(&all, "/wood");
    assert!(
        wood.iter()
            .zip(wanted)
            .all(|(is, wanted)| (is - wanted).abs() < 0.001),
        "{wood:?}"
    );
    assert_eq!(wood.len(), wanted.len());
    let all = play(&example("x*5   in 4   /wood 1"), 4);
    assert_eq!(
        (beats(&all, "/wood").len(), beats(&all, "/bell").len()),
        (5, 7)
    );
}

#[test]
fn numbers_count_up_the_key_or_from_the_chord() {
    let all = play(&example("1 3 5 8   in 4   /note {hit.note}"), 4);
    assert_eq!(firsts(&all, "/note"), [62.0, 65.0, 69.0, 74.0]);
    let all = play(
        &example("changes = Dm7 Bb F A7   in 16   /chord {hit.note} {ms(hit.length)}"),
        16,
    );
    let bass = [
        [38., 38., 45.],
        [46., 46., 53.],
        [41., 41., 48.],
        [45., 45., 52.],
    ];
    assert_eq!(firsts(&all, "/bass"), bass.concat());
    // A minor over E.
    assert_eq!(
        firsts(&play("e.534 /a {hit.note}", 4), "/a"),
        [64.0, 69.0, 72.0, 76.0]
    );
}

#[test]
fn a_ramp_goes_up_over_three_bars_and_down_in_one() {
    let all = play(&example("0~1 _ _ 1~0   in 16   /filter {hit.value}"), 16);
    let wanted = [(0.0, "0.0"), (12.0, "1.0"), (12.0, "1.0"), (16.0, "0.0")];
    let wanted = wanted.map(|(beat, value)| (beat, format!("/filter {value}")));
    assert_eq!(all, wanted);
}

#[test]
fn rows_draw_apart_and_a_name_has_them_draw_together() {
    // On beats 0 and 2 of each bar both rows play.
    let both = |line: &str| {
        let all = play(&example(line), 64);
        let (bass, bell) = (firsts(&all, "/bass"), firsts(&all, "/bell"));
        assert_eq!((bass.len(), bell.len()), (32, 64));
        let bell = bell.into_iter().step_by(2);
        bass.into_iter().zip(bell).filter(|(a, b)| a == b).count()
    };
    let apart = both("x . x .   /bass {pick(36, 41, 43)}");
    assert!((3..20).contains(&apart), "{apart} of 32");
    assert_eq!(both("x . x .   /bass {pick(36, 41, 43; root)}"), 32);
    // One row's two messages go to one lamp.
    let all = play(&example("  /lamp/{pick(1..8)}/on 1"), 16);
    let lamps: Vec<_> = all
        .iter()
        .filter_map(|(_, text)| text.split('/').nth(2))
        .collect();
    assert_eq!(lamps.len(), 32);
    assert!(lamps.chunks(2).all(|pair| pair[0] == pair[1]), "{lamps:?}");
}

#[test]
fn a_script_plays_at_once_on_its_defaults() {
    let all = play(&example("control tone 0.5"), 16);
    let hats = firsts(&all, "/hat");
    assert!((30..60).contains(&hats.len()), "{} of 64", hats.len());
    assert!(hats.iter().all(|tone| *tone == 0.5));
    let build = play(&example("10~100   in 16   surface.busy = hit.value"), 16);
    assert!((4..26).contains(&beats(&build, "/hat").len()));
}

/// The limits it gives are the ones in force.
#[test]
fn the_limits_are_the_engines() {
    use qtable_engine::script::{BURST, MAX_DEEP, MAX_EMITS, MAX_STEPS, MAX_STEPS_IN_TEXT, RATE};
    let page = page();
    let row = |what: &str, most: &str| {
        let line = page
            .lines()
            .find(|line| line.starts_with(&format!("| {what}")));
        let line = line.unwrap_or_else(|| panic!("no row {what:?}"));
        assert!(line.contains(&format!("| {most} ")), "{line}");
    };
    assert_eq!((RATE, BURST, MAX_EMITS), (1000.0, 256.0, 256));
    row("Messages a second from one", "1,000");
    row("Messages a second from all", "1,000");
    row("Messages at once", "256");
    assert_eq!((MAX_STEPS, MAX_STEPS_IN_TEXT, MAX_DEEP), (4096, 65536, 16));
    row("Steps in one row", "4,096");
    row("Steps in one script", "65,536");
    row("Brackets and names", "16 deep");
    row("Messages for one row", "16");
    let many = |count| format!("x{}", "\n  /a".repeat(count));
    assert!(read(&many(16)).is_ok() && read(&many(17)).is_err());
}

/// Whoever finds a form in the app's Reference can read about it: each stands in code in one of the two guides.
#[test]
fn the_guides_hold_every_entry() {
    let code: Vec<_> = ["scripts", "expressions"]
        .into_iter()
        .flat_map(|name| code(&doc(name)))
        .collect();
    let holds = |form: &str| {
        let form = form.split_whitespace().collect::<Vec<_>>().join(" ");
        code.iter().any(|held| match held.find(&form) {
            // A mark or a name of its own, and not letters of a longer one.
            Some(at) => {
                let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric());
                let (before, after) = (&held[..at], &held[at + form.len()..]);
                let (first, last) = (form.chars().next(), form.chars().last());
                !(part(before.chars().last()) && part(first)
                    || part(after.chars().next()) && part(last))
            }
            None => false,
        })
    };
    let missing: Vec<_> = reference::all()
        .iter()
        .flat_map(|entry| match entry.group {
            // Several words that make one line, and not spellings.
            Group::Lines => vec![entry.form.to_owned()],
            // `log(x), log(x, base)` are two.
            _ => {
                let forms = entry.form.replace("), ", ")  ");
                forms.split("  ").map(str::to_owned).collect()
            }
        })
        .filter(|form| !holds(form))
        .collect();
    assert!(missing.is_empty(), "in neither guide: {missing:?}");
}
