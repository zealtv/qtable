//! Every case in `tests/fixtures/rows/cases.json`, each worked by hand from the notation's rules.
use super::super::super::{Kind, Program, Script, Stretch, Turn, read as read_text};
use super::super::mark::Sound;
use super::*;
use crate::model::{Draw, MessageArgument, MessageLine, OscAddress, TICKS_PER_BEAT, no_references};
use crate::oscquery::json::{Json, parse};
use crate::script::{Outputs, Run};

fn cases() -> Vec<Json> {
    let text = include_str!("../../../tests/fixtures/rows/cases.json");
    let file = parse(text, 16).expect("the cases are JSON");
    file.get("cases")
        .and_then(Json::as_array)
        .expect("cases")
        .to_vec()
}

fn text<'a>(json: &'a Json, key: &str) -> &'a str {
    json.get(key)
        .and_then(Json::as_str)
        .unwrap_or_else(|| panic!("no {key}"))
}

fn number(json: &Json, key: &str) -> u32 {
    json.get(key)
        .and_then(Json::as_u64)
        .unwrap_or_else(|| panic!("no {key}")) as u32
}

fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    json.get(key).and_then(Json::as_array).unwrap_or_default()
}

fn beats(text: &str) -> f64 {
    let (over, under) = text.split_once('/').unwrap_or((text, "1"));
    over.parse::<f64>().unwrap() / under.parse::<f64>().unwrap()
}

fn said(beats: Beats) -> String {
    match beats.parts() {
        (over, 1) => over.to_string(),
        (over, under) => format!("{over}/{under}"),
    }
}

fn bar(case: &Json) -> Beats {
    let ticks = beats(text(case, "bar")) * TICKS_PER_BEAT as f64;
    Beats::from_ticks(BeatTime(ticks as u64)).unwrap()
}

/// A value as the cases write it: a Float shows its point, and three places at most.
fn shown(value: &OscArgument) -> String {
    match value {
        OscArgument::Int(value) => value.to_string(),
        OscArgument::Float(value) => {
            let value = (f64::from(*value) * 1000.0).round() / 1000.0;
            format!("{value:?}")
        }
        OscArgument::Bool(value) => value.to_string(),
        OscArgument::String(value) => value.clone(),
        OscArgument::Colour(value) => format!("{value:?}"),
    }
}

/// What an expression sends, or None where it draws or reads a control, which stand as typed.
fn worked(expression: &Expression, draw: &Draw) -> Option<String> {
    let draws = ["pick(", "rand(", "shuffle(", "chance(", "step("];
    if !expression.references().is_empty() || draws.iter().any(|d| expression.text().contains(d)) {
        return None;
    }
    let value = expression.evaluate_with(draw, &no_references);
    Some(shown(&value.unwrap_or_else(|| {
        panic!("{} has no value", expression.text())
    })))
}

fn sent(line: &MessageLine, draw: &Draw) -> String {
    let argument = |argument: &MessageArgument, braces: bool| match argument.expression() {
        Some(expression) => worked(expression, draw).unwrap_or_else(|| {
            if braces {
                format!("{{{}}}", expression.text())
            } else {
                expression.text().to_owned()
            }
        }),
        None => argument.text(),
    };
    match line {
        MessageLine::Message(message) => {
            // An address that draws or reads a control stands as typed.
            let typed = message
                .path
                .expressions()
                .any(|part| worked(part, draw).is_none());
            let address = if typed || message.path.is_constant() {
                message.path.address().clone()
            } else {
                message
                    .path
                    .evaluate(draw, &no_references)
                    .expect("an address")
            };
            let mut text = match address {
                OscAddress::Absolute(address) => format!("abs {address}"),
                OscAddress::Relative(address) => address,
            };
            for value in &message.arguments {
                text += " ";
                text += &argument(value, true);
            }
            text
        }
        MessageLine::Setter(setter) => format!(
            "{} {} {}",
            setter.target().text(),
            setter.assign().text(),
            argument(setter.value(), false)
        ),
        MessageLine::Comment(text) => text.clone(),
    }
}

/// The first `count` hits of a row, as the cases write them.
fn hits(rows: &Rows, line: u16, count: usize, bar: Beats) -> Vec<String> {
    let row = rows
        .row(line)
        .unwrap_or_else(|| panic!("no row on line {line}"));
    let mut head = Head::new(row.length.unwrap_or(bar));
    let mut all = Vec::new();
    while all.len() < count {
        let laid = &row.hits.all[head.mark].laid;
        let pass = Beats::whole(head.pass).unwrap();
        let beat = pass.add(laid.start).unwrap().times(head.length).unwrap();
        let sounded = sounded(row, &head, 0, bar).unwrap();
        let mut each = Vec::new();
        for index in 0..sounded.times() {
            let hit = sounded.hit(index);
            let draw = Draw {
                count: u64::from(hit.n),
                time: crate::model::SendTime::at(BeatTime(0), 120.0, None),
                ..Draw::default()
            }
            .of_row(hit.read(0.0));
            let sends = row.block.lines.iter().map(|line| sent(line, &draw));
            each.push(sends.collect::<Vec<_>>());
        }
        let half = matches!(laid.mark.sound, Sound::Drum { half: true, .. });
        let chance = match &row.chance {
            Chance::Always if half => "50".into(),
            Chance::Always => String::new(),
            Chance::Percent(share) => format!("{}", share * if half { 0.5 } else { 1.0 }),
            Chance::Worked { expression, .. } => format!("{{{}}}", expression.text()),
        };
        let ramp = match sounded.hit(0).ramp {
            Some(ramp) => format!("{} {} {}", sounded.hit(0).value, ramp.to, ramp.smooth),
            None => String::new(),
        };
        let Marked { at: spot, through } = rows.mark(line, head.mark as u16).unwrap();
        let mut places = vec![format!("{}:{}-{}", spot.line, spot.from, spot.to)];
        places.extend(
            through
                .iter()
                .map(|(name, at)| format!("{name} {}:{}-{}", at.line, at.from, at.to)),
        );
        let length = said(laid.span.times(head.length).unwrap());
        for sends in each {
            all.push(format!(
                "{} for {length}: {sends:?} chance {chance} ramp {ramp} at {places:?}",
                said(beat)
            ));
        }
        head.step(row);
    }
    all.truncate(count);
    all
}

fn wanted(hit: &Json) -> String {
    let sends: Vec<&str> = list(hit, "sends").iter().filter_map(Json::as_str).collect();
    let chance = hit.get("chance").map_or(String::new(), |chance| {
        chance
            .as_str()
            .map_or_else(|| chance.as_f64().unwrap().to_string(), str::to_owned)
    });
    let ramp = hit.get("ramp").map_or(String::new(), |ramp| {
        let end = |key| ramp.get(key).and_then(Json::as_f64).unwrap();
        let smooth = ramp.get("smooth").and_then(Json::as_bool).unwrap();
        format!("{} {} {smooth}", end("from"), end("to"))
    });
    let place = |at: &Json| {
        format!(
            "{}:{}-{}",
            number(at, "line"),
            number(at, "col"),
            number(at, "end")
        )
    };
    let mut places = vec![place(hit.get("mark").unwrap())];
    places.extend(
        list(hit, "via")
            .iter()
            .map(|via| format!("{} {}", text(via, "name"), place(via))),
    );
    format!(
        "{} for {}: {sends:?} chance {chance} ramp {ramp} at {places:?}",
        text(hit, "beat"),
        text(hit, "length")
    )
}

/// `hit.value` of the ramps on `line` at `beat`: of the one that ends there where `starts` is false
/// and two meet.
fn value_at(rows: &Rows, line: u16, beat: f64, starts: bool, bar: Beats) -> f64 {
    let row = rows.row(line).unwrap();
    let mut head = Head::new(row.length.unwrap_or(bar));
    let mut found = None;
    for _ in 0..64 {
        let laid = &row.hits.all[head.mark].laid;
        let from = (head.pass as f64 + laid.start.as_f64()) * head.length.as_f64();
        let length = laid.span.as_f64() * head.length.as_f64();
        let through = (beat - from) / length;
        let ramps = matches!(laid.mark.sound, Sound::Ramp(..));
        if ramps && (-1e-9..=1.0 + 1e-9).contains(&through) && (found.is_none() || starts) {
            let hit = sounded(row, &head, 0, bar).unwrap().hit(0);
            found = Some(hit.read(through).value);
        }
        head.step(row);
    }
    found.unwrap_or_else(|| panic!("no value at {beat}"))
}

fn kind(kind: &Kind) -> (&'static str, String, String, &'static str) {
    let number = |whole: bool| if whole { "Int" } else { "Float" };
    let span = |(low, high): &(f64, f64)| format!("{low} to {high}");
    match kind {
        Kind::Number {
            default,
            range,
            whole,
        } => ("number", default.to_string(), span(range), number(*whole)),
        Kind::Switch { default } => {
            let value = if *default { "on" } else { "off" };
            ("switch", value.into(), "off, on".into(), "Bool")
        }
        Kind::List { options } => {
            let all: Vec<String> = options.iter().map(shown).collect();
            let ty = match &options[0] {
                OscArgument::Int(_) => "Int",
                OscArgument::Float(_) => "Float",
                _ => "String",
            };
            ("list", all[0].clone(), all.join(", "), ty)
        }
        Kind::Pad {
            default: (x, y),
            range,
            whole,
        } => ("pad", format!("{x}, {y}"), span(range), number(*whole)),
    }
}

/// Everything that differs between one case and what the reader makes of it.
fn differences(case: &Json) -> Vec<String> {
    let mut wrong = Vec::new();
    let mut same = |what: String, got: String, want: String| {
        if got != want {
            wrong.push(format!("  {what}\n    got  {got}\n    want {want}"));
        }
    };
    let source = text(case, "text");
    let bar = bar(case);
    let rows = match super::super::read(source) {
        Ok(rows) => rows,
        Err(mistakes) => {
            let got: Vec<String> = mistakes
                .iter()
                .map(|m| format!("{}:{}-{} {}", m.at.line, m.at.from, m.at.to, m.said))
                .collect();
            let want: Vec<String> = list(case, "refusals")
                .iter()
                .map(|r| {
                    let place = [number(r, "line"), number(r, "col"), number(r, "end")];
                    format!(
                        "{}:{}-{} {}",
                        place[0],
                        place[1],
                        place[2],
                        text(r, "words")
                    )
                })
                .collect();
            same(
                "refused".into(),
                got.join("\n         "),
                want.join("\n         "),
            );
            return wrong;
        }
    };
    let reads = case.get("reads").and_then(Json::as_bool).unwrap();
    same("reads".into(), "true".into(), reads.to_string());
    let got: Vec<String> = rows
        .notices()
        .iter()
        .map(|n| format!("{} {}", n.at.line, n.said))
        .collect();
    let want: Vec<String> = list(case, "notices")
        .iter()
        .map(|n| format!("{} {}", number(n, "line"), text(n, "words")))
        .collect();
    same("notices".into(), got.join("; "), want.join("; "));
    if case.get("controls").is_some() {
        let mut got: Vec<&str> = Vec::new();
        for name in rows.reads() {
            if !got.contains(&name.name.parameter.0.as_str()) {
                got.push(&name.name.parameter.0);
            }
        }
        let want: Vec<&str> = list(case, "controls")
            .iter()
            .filter_map(Json::as_str)
            .collect();
        same("controls".into(), got.join(" "), want.join(" "));
    }
    if case.get("defaults").is_some() {
        let got: Vec<String> = rows
            .controls()
            .iter()
            .map(|control| format!("{} {:?}", control.name, kind(&control.kind)))
            .collect();
        let want: Vec<String> = list(case, "defaults")
            .iter()
            .map(|d| {
                let sends = text(d, "sends");
                let types = ["Int", "Float", "Bool", "String"];
                let ty = types.into_iter().find(|ty| sends.contains(ty)).unwrap();
                let kind = (text(d, "kind"), text(d, "value"), text(d, "range"), ty);
                format!("{} {kind:?}", text(d, "name"))
            })
            .collect();
        same(
            "defaults".into(),
            got.join("\n         "),
            want.join("\n         "),
        );
    }
    let mut by_line: std::collections::BTreeMap<u16, Vec<String>> = Default::default();
    for hit in list(case, "hits") {
        let line = number(hit, "line") as u16;
        by_line.entry(line).or_default().push(wanted(hit));
    }
    let playing: Vec<u16> = rows.0.rows.iter().map(|row| row.line).collect();
    same(
        "the rows that send".into(),
        format!("{playing:?}"),
        format!("{:?}", by_line.keys().collect::<Vec<_>>()),
    );
    for (line, want) in &by_line {
        if playing.contains(line) {
            let got = hits(&rows, *line, want.len(), bar);
            same(
                format!("line {line}"),
                got.join("\n         "),
                want.join("\n         "),
            );
        }
    }
    for (line, want) in case
        .get("passes")
        .and_then(Json::as_object)
        .unwrap_or_default()
    {
        let row = rows.row(line.parse().unwrap()).unwrap();
        let length = said(row.length.unwrap_or(bar));
        same(
            format!("the pass of line {line}"),
            length,
            want.as_str().unwrap().into(),
        );
    }
    for values in list(case, "values") {
        let line = number(values, "line") as u16;
        let mut last = "";
        for pair in list(values, "at") {
            let pair = pair.as_array().unwrap();
            let (at, want) = (pair[0].as_str().unwrap(), pair[1].as_f64().unwrap());
            let got = value_at(&rows, line, beats(at), at == last, bar);
            let got = (got * 10_000.0).round() / 10_000.0;
            same(
                format!("line {line} at beat {at}"),
                got.to_string(),
                want.to_string(),
            );
            last = at;
        }
    }
    wrong
}

#[test]
fn every_case_holds() {
    let cases = cases();
    assert_eq!(cases.len(), 198, "cases were added or lost");
    let mut wrong = Vec::new();
    for case in &cases {
        let differs = differences(case);
        if !differs.is_empty() {
            wrong.push(format!(
                "{} {}\n{}",
                text(case, "id"),
                text(case, "title"),
                differs.join("\n")
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} cases differ\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What `text` emits from `from` to `to`, asked in stretches whose lengths go round `lengths`, and how
/// many it drops.
fn played(text: &str, bar: Beats, span: (u64, u64), lengths: &[u64]) -> (Vec<Emit>, u32) {
    let program = read_text(text).unwrap();
    let (over, under) = bar.parts();
    let mut script: Box<dyn Script> = program.start(BeatTime(over * TICKS_PER_BEAT / under));
    let mut run = Run::new(&Draw::default());
    let outputs = Outputs {
        count: 1,
        frames: 30.0,
    };
    let (mut all, mut dropped) = (Vec::new(), 0);
    let (mut from, to) = span;
    for length in lengths.iter().cycle() {
        if from >= to {
            break;
        }
        let end = (from + length).min(to);
        let stretch = Stretch {
            from: BeatTime(from),
            to: BeatTime(end),
            place: None,
            seconds: from as f64 / TICKS_PER_BEAT as f64 / 2.0,
            tempo: 120.0,
        };
        let mut turn = Turn::new(&*program, stretch, &[], Draw::default(), outputs, &mut run);
        script.render(&mut turn);
        let (emits, lost) = turn.finish();
        all.extend(emits);
        dropped += lost;
        from = end;
    }
    (all, dropped)
}

#[test]
fn how_the_stretches_fall_changes_nothing() {
    for case in cases().iter().filter(|case| !list(case, "hits").is_empty()) {
        let (source, bar) = (text(case, "text"), bar(case));
        let to = 40 * TICKS_PER_BEAT;
        let once = played(source, bar, (0, to), &[960]);
        assert_eq!(once.1, 0, "{}", text(case, "id"));
        for lengths in [&[11][..], &[1920], &[1, 0, 700, 13], &[480, 1, 1]] {
            assert!(
                once == played(source, bar, (0, to), lengths),
                "{} by {lengths:?}",
                text(case, "id")
            );
        }
    }
}

#[test]
fn a_row_plays_what_its_marks_say() {
    for case in cases() {
        let Ok(rows) = super::super::read(text(&case, "text")) else {
            continue;
        };
        let bar = bar(&case);
        let to = BeatTime(40 * TICKS_PER_BEAT);
        let (emits, _) = played(text(&case, "text"), bar, (0, to.0), &[300]);
        for row in &rows.0.rows {
            let always = |sound: &Sound| !matches!(sound, Sound::Drum { half: true, .. });
            if !matches!(row.chance, Chance::Always) {
                continue;
            }
            let mut head = Head::new(row.length.unwrap_or(bar));
            let mut want = Vec::new();
            while let Some(at) = head.next(row).filter(|at| *at < to) {
                let sounded = sounded(row, &head, 0, bar).unwrap();
                if always(&row.hits.all[head.mark].laid.mark.sound) {
                    want.extend(
                        (0..sounded.times())
                            .map(|k| (at, head.mark, sounded.hit(k).read(0.0), sounded.hit(k).n)),
                    );
                }
                head.step(row);
            }
            let of_row = emits.iter().filter(|emit| emit.line == row.line);
            let of_row =
                of_row.filter(|e| always(&row.hits.all[usize::from(e.mark)].laid.mark.sound));
            let got: Vec<_> = of_row
                .map(|e| (e.at, usize::from(e.mark), e.hit.read(0.0), e.hit.n))
                .collect();
            assert!(got == want, "{} line {}", text(&case, "id"), row.line);
        }
    }
}

#[test]
fn a_clip_that_takes_over_comes_in_part_way() {
    for case in cases().iter().filter(|case| !list(case, "hits").is_empty()) {
        let (source, bar) = (text(case, "text"), bar(case));
        let to = 40 * TICKS_PER_BEAT;
        let (whole, _) = played(source, bar, (0, to), &[960]);
        for from in [1, 777, 5 * TICKS_PER_BEAT, 17 * TICKS_PER_BEAT + 480] {
            let (part, dropped) = played(source, bar, (from, to), &[500]);
            assert_eq!(dropped, 0);
            let rest = whole.iter().filter(|emit| emit.at.0 >= from);
            assert!(rest.eq(part.iter()), "{} from {from}", text(case, "id"));
        }
    }
}
