//! Every offer, taken where it is offered, can be finished as a line that parses. So a name the list has and
//! the grammar lacks fails here.
use super::*;
use crate::model::MessageBlock;

/// A place to type in, written `|`, and what closes the line after it.
const PLACES: [(&str, &str); 9] = [
    ("/a {|", "}"),
    ("/a {1 + |", "}"),
    ("/a {max(1, |", ")}"),
    ("/{|", "}/on"),
    ("/{1 + |", "}/on"),
    ("|", " = 1"),
    ("surface.tilt = |", ""),
    ("surface.tilt += |", ""),
    ("surface.look = |", ""),
];

/// What may follow `offer` once it is taken: nothing, or for a function what its example holds, and plain
/// numbers for a place that won't take those.
fn ends(offer: &Offer) -> Vec<String> {
    let OfferKind::Name(name, _) = offer.kind else {
        return vec![String::new()];
    };
    if !name.inserts.ends_with('(') {
        return vec![String::new()];
    }
    let held = &name.example[name.example.find(name.inserts).unwrap() + name.inserts.len()..];
    let mut open = 1;
    let close = held.find(|c| {
        open += i32::from(c == '(') - i32::from(c == ')');
        open == 0
    });
    let example = &held[..close.unwrap()];
    let plain = ["1", "1, 2", "1..4"];
    let all = std::iter::once(example).chain(plain);
    all.map(|held| format!("{held})")).collect()
}

/// Whether `line` parses, as it stands or with what its refusal says to write in place of what it holds: an
/// address takes a Float once it is rounded.
fn parses(line: &str) -> Result<(), String> {
    let Err(refused) = MessageBlock::parse(line) else {
        return Ok(());
    };
    let refused = refused.to_string();
    let advised = refused.split_once("; write ").and_then(|(_, write)| {
        let (open, close) = (line.find('{')?, line.rfind('}')?);
        Some(format!("{}{write}{}", &line[..=open], &line[close..]))
    });
    match advised {
        Some(line) => MessageBlock::parse(&line).map_err(|e| format!("{line}: {e}")),
        None => Err(format!("{line}: {refused}")),
    }
    .map(|_| ())
}

/// Takes every offer at `marked`, and those after the dot of a scope, and gives how many it took.
fn take_all(p: &Project, marked: &str, close: &str) -> usize {
    let (line, found) = at(p, marked);
    let Some(found) = found else { return 0 };
    let mut taken = 0;
    for (index, offer) in found.offers.iter().enumerate() {
        let (mut line, caret) = found.take(&line, index).expect("it can be taken");
        taken += 1;
        if matches!(offer.kind, OfferKind::Name(name, _) if name.is_scope()) {
            line.insert(caret, '|');
            let under = take_all(p, &line, close);
            assert!(under > 0, "nothing under {line}");
            taken += under;
            continue;
        }
        let tries = ends(offer).into_iter();
        let tries: Vec<_> = tries
            .map(|end| parses(&format!("{line}{end}{close}")))
            .collect();
        assert!(tries.iter().any(Result::is_ok), "{tries:#?}");
    }
    taken
}

#[test]
fn whatever_is_offered_parses_once_it_is_taken_where_it_is_offered() {
    let p = desk();
    for (place, close) in PLACES {
        // Inside an expression a name is offered from its second letter.
        let firsts = NAMES.iter().map(|name| &name.inserts[..2]);
        let mut firsts: Vec<_> = firsts.collect();
        firsts.sort_unstable();
        firsts.dedup();
        let each = firsts
            .iter()
            .map(|first| place.replace('|', &format!("{first}|")));
        let taken: usize = each.map(|marked| take_all(&p, &marked, close)).sum();
        assert!(taken > 0, "nothing on offer at {place}");
        take_all(&p, place, close);
    }
}

#[test]
fn what_a_row_lends_is_not_offered_in_a_clips_own_message() {
    let p = desk();
    for marked in [
        "/a {hit.|",
        "/{hit.|",
        "/a {1 + hit.|",
        "surface.tilt = hit.|",
    ] {
        assert_eq!(shown(&p, marked), ["n"], "{marked}");
    }
}

#[test]
fn a_length_in_time_is_offered_as_an_argument_and_not_in_an_address() {
    let p = desk();
    for (marked, offered) in [("/a {|", true), ("/{|", false), ("/{round(ms|", false)] {
        let shown = shown(&p, marked);
        assert_eq!(shown.contains(&"ms(".to_owned()), offered, "{marked}");
        assert_eq!(shown.contains(&"sec(".to_owned()), offered, "{marked}");
    }
}
