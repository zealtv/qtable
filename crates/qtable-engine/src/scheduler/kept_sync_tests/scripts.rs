//! The same with scripts in the set: clips whose rows set controls, one beside an envelope and lines that
//! write the same control, and one on controls nothing else drives, one of them moved by the LFO.
use super::*;

/// What the scripts of the first strip's clip and of the last's may say.
const TEXTS: [[&str; 5]; 2] = [
    [
        "x in 1/4\n  surface.level = 0.3\n  /s {surface.level}",
        "x in 1/8\n  surface.cue += 1\n  /s {surface.cue}",
        "0>1 . in 1\n  surface.level = hit.value\n  /s {surface.level}",
        "x in 1/8   /s {surface.level}",
        "",
    ],
    [
        "x in 1/4\n  surface.p0 += 0.03\n  /s {surface.p0}",
        "x in 1/8   surface.p2 = rand(0, 1)",
        "0>1 . in 1\n  surface.p2 = hit.value\n  surface.p5 = hit.value\n  /s {surface.p2}",
        "x . in 1/2   surface.p2 = 0.9\nx in 1/8   surface.p0 = surface.p2",
        "",
    ],
];

fn of(strip: usize) -> Option<&'static [&'static str; 5]> {
    match strip {
        0 => Some(&TEXTS[0]),
        3 => Some(&TEXTS[1]),
        _ => None,
    }
}

pub(super) fn write(p: &mut Project, strip: usize, text: usize) -> Option<()> {
    let text = of(strip)?[text];
    let track = p.tracks.iter_mut().find(|t| t.id == STRIPS[strip])?;
    track.slots[0].clip.as_mut()?.script = text.into();
    Some(())
}

/// The set with a clip on the last strip too, which holds a script alone, and one on the first.
fn scripted() -> Project {
    let mut p = set();
    let mut clip = p.tracks[2].slots[0].clip.clone().unwrap();
    clip.id = p.next_clip_id();
    clip.lanes.clear();
    clip.events.clear();
    p.tracks[3].slots[0].clip = Some(clip);
    for strip in [0, 3] {
        write(&mut p, strip, 0).unwrap();
    }
    p.validate().unwrap();
    p
}

fn scripts() -> impl Strategy<Value = Act> {
    prop_oneof![
        6 => (prop_oneof![Just(0usize), Just(3)], 0usize..5).prop_map(|(on, n)| Act::Script(on, n)),
        2 => (prop_oneof![Just(0usize), Just(3)]).prop_map(Act::Launch),
        2 => Just(Act::Unlane(0, 0)),
        2 => (prop_oneof![Just((0usize, 1usize)), Just((3, 0)), Just((3, 2)), Just((3, 5))], 0.0f64..1.0)
            .prop_map(|((on, n), v)| Act::Turn(on, n, v)),
        1 => Just(Act::ReEnable),
    ]
}

fn scripted_acts() -> impl Strategy<Value = Vec<(Duration, Act)>> {
    let acts = prop_oneof![1 => act(), 1 => scripts()];
    prop::collection::vec((0u64..900_000, acts), 1..16).prop_map(|acts| {
        let mut acts: Vec<_> = acts.into_iter().map(|(at, act)| (US(at), act)).collect();
        acts.sort_by_key(|(at, _)| *at);
        acts
    })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: cases(),
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn a_sync_that_keeps_does_what_one_that_builds_does_with_scripts_that_set(acts in scripted_acts()) {
        agree(&scripted(), &acts)?;
    }
}

/// The scripts do play in these sets, and set what they say.
#[test]
fn the_scripts_of_the_set_are_played() {
    let play = all_agree(
        &scripted(),
        &each(&[Act::Script(0, 1), Act::Same, Act::Script(3, 2), Act::Same]),
    );
    let from = |address: &[u8]| {
        let all = play.datagrams.iter();
        all.filter(|d| d.bytes.starts_with(address)).count()
    };
    assert!(from(b"/s\0") > 4, "{} messages", from(b"/s\0"));
    let moved = |strip: usize, number: usize| {
        let field = argument(strip, number).on(STRIPS[strip]);
        let values = play.looks.iter().flat_map(|look| &look.values);
        let of = values.filter(|value| value.field == field);
        of.map(|value| value.value.to_bits())
            .collect::<std::collections::HashSet<_>>()
    };
    for (strip, number) in [(0, 0), (3, 0), (3, 2)] {
        let moved = moved(strip, number);
        assert!(moved.len() > 1, "{strip} {number}: {moved:?}");
    }
}
