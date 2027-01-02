//! What is on offer at a caret, written `|` in these lines, and what taking a row types.
use super::*;

mod taken;

fn parameter(key: &str, name: &str, fields: Vec<FieldDef>) -> ParameterDef {
    ParameterDef {
        key: EntryKey(key.into()),
        name: name.into(),
        path: OscAddress::Relative(format!("/{key}")),
        fields,
        send_mode: SendMode::Continuous,
        description: String::new(),
        source: None,
    }
}

fn field(key: &str, ty: FieldType, control: Control) -> FieldDef {
    let mut field = FieldDef::new(FieldKey(key.into()), ty, true);
    field.control = control;
    field
}

fn choice(options: &[(&str, OscArgument)]) -> FieldDef {
    let mut field = field("v", FieldType::of(&options[0].1), Control::Enum);
    field.default = options[0].1.clone();
    field.options = options
        .iter()
        .map(|(label, value)| EnumOption {
            label: (*label).into(),
            value: value.clone(),
        })
        .collect();
    field
}

fn text(value: &str) -> OscArgument {
    OscArgument::String(value.into())
}

fn number(key: &str) -> FieldDef {
    field(key, FieldType::Float, Control::Slider)
}

fn add_surface(p: &mut Project, track: &mut Track, id: u64, name: &str, keys: Vec<ParameterDef>) {
    let mut device = NewDevice::Surface.build(DeviceId(id), &mut p.definitions);
    device.name = name.into();
    track.devices.push(device);
    let view = track
        .surface_view_mut(&mut p.definitions, DeviceId(id))
        .unwrap();
    view.into_definition().parameters.extend(keys);
}

fn set_variables(track: &mut Track, id: u64, variables: &[(&str, &str)]) {
    let device = track.device_mut(DeviceId(id)).unwrap();
    device.kind.surface_mut().unwrap().variables = variables
        .iter()
        .map(|(name, values)| {
            let values = VariableValues::parse(values).unwrap();
            PathVariable::new(VariableKey((*name).into()), *name, values)
        })
        .collect();
}

/// One Surface, Desk: a Float, a Float and a Bool of one parameter, a Toggle, two Enums, a String that an
/// address can't take, a text no message can read and an argument that takes a variable.
fn desk() -> Project {
    let mut p = Project::default();
    let mut track = Track::new(TrackId(1), "Layer", 1);
    let mut follows = number("v");
    follows.variable = Some("box".into());
    let keys = vec![
        parameter("tilt", "Tilt", vec![number("v")]),
        parameter("cut-off", "Filter", vec![number("v")]),
        parameter(
            "level",
            "Level",
            vec![
                number("track"),
                field("on", FieldType::Bool, Control::Toggle),
            ],
        ),
        parameter(
            "strobe",
            "",
            vec![field("v", FieldType::Bool, Control::Toggle)],
        ),
        parameter(
            "look",
            "Look",
            vec![choice(&[
                ("", text("still")),
                ("", text("warm")),
                ("", text("warmer")),
                ("", text("1/4")),
                ("", text("hit.n")),
            ])],
        ),
        parameter(
            "mode",
            "Mode",
            vec![choice(&[
                ("Off", OscArgument::Int(10)),
                ("Slow", OscArgument::Int(1)),
            ])],
        ),
        parameter(
            "note",
            "Note",
            vec![field("v", FieldType::String, Control::Text)],
        ),
        parameter("box", "Box", vec![follows]),
    ];
    add_surface(&mut p, &mut track, 1, "Desk", keys);
    let variables = [
        ("box", "0..48"),
        ("side", "left, right"),
        ("any", "0..3, main"),
    ];
    set_variables(&mut track, 1, &variables);
    p.tracks.push(track);
    p.seed_values();
    p
}

/// Two Surfaces: both have `opacity`, and each a key of its own.
fn layers(first: &str, second: &str) -> Project {
    let mut p = Project::default();
    let mut track = Track::new(TrackId(1), "Layer", 1);
    let own = |key, name| {
        vec![
            parameter("opacity", "Opacity", vec![number("v")]),
            parameter(key, name, vec![number("v")]),
        ]
    };
    add_surface(&mut p, &mut track, 1, first, own("blend", "Blend"));
    add_surface(&mut p, &mut track, 2, second, own("gain", "Gain"));
    set_variables(&mut track, 1, &[("box", "0..4"), ("row", "0..4")]);
    set_variables(&mut track, 2, &[("box", "0..4")]);
    p.tracks.push(track);
    p.seed_values();
    p
}

/// The line `marked` says and what is on offer at its `|`.
fn at(p: &Project, marked: &str) -> (String, Option<Completion>) {
    let caret = marked.find('|').expect("a caret");
    let line = marked.replacen('|', "", 1);
    let found = p.tracks[0].completion(&p.definitions, &line, caret);
    (line, found)
}

fn shown(p: &Project, marked: &str) -> Vec<String> {
    let (_, found) = at(p, marked);
    found.map_or(Vec::new(), |found| {
        found.offers.into_iter().map(|offer| offer.shown).collect()
    })
}

/// The line with the offer shown as `row` taken, with the caret it leaves.
fn taken(p: &Project, marked: &str, row: &str) -> String {
    let (line, found) = at(p, marked);
    let found = found.unwrap_or_else(|| panic!("nothing on offer at {marked}"));
    let index = found
        .offers
        .iter()
        .position(|offer| offer.shown == row)
        .unwrap_or_else(|| panic!("{row} isn't on offer at {marked}"));
    let (mut line, caret) = found.take(&line, index).expect("a row that can be taken");
    line.insert(caret, '|');
    line
}

#[test]
fn an_expression_opens_on_every_name_and_narrows_as_it_is_typed() {
    let p = desk();
    let all: Vec<_> = NAMES.iter().map(|name| name.inserts).collect();
    for open in ["/a {|", "/a {|}", "abs /a 1 {|", "/a {| * 2}"] {
        assert_eq!(shown(&p, open), all, "{open}");
    }
    let mut placed = all.clone();
    placed.retain(|name| !["ms(", "sec("].contains(name));
    for open in ["/{|}/on", "/{|/on"] {
        assert_eq!(shown(&p, open), placed, "{open}");
    }
    // Straight after the brace one letter narrows it.
    assert_eq!(shown(&p, "/a {h|"), ["hit.n"]);
    assert_eq!(
        shown(&p, "/a {s|}"),
        [
            "surface.",
            "set.beat",
            "set.tempo",
            "shuffle(",
            "step(",
            "scale(",
            "sin(",
            "sqrt(",
            "sign(",
            "sec("
        ]
    );
    assert_eq!(shown(&p, "/a {ro|"), ["round("]);
    // A brace typed into a message that goes on after it.
    assert_eq!(shown(&p, "/{ro|/on 1"), ["round("]);
    assert_eq!(taken(&p, "/{surface.ti|/on", "tilt"), "/{surface.tilt|/on");
    // A scope counts what follows its dot, and one with nothing to name isn't offered.
    let (_, found) = at(&p, "/a {|");
    let counts: Vec<_> = found
        .unwrap()
        .offers
        .iter()
        .filter_map(|offer| match offer.kind {
            OfferKind::Name(_, count) => count,
            _ => None,
        })
        .collect();
    assert_eq!(counts, [7, 2]);
    let mut bare = desk();
    bare.tracks[0].devices.clear();
    assert_eq!(shown(&bare, "/a {|")[0], "hit.n");
    assert!(shown(&bare, "/a {surface.|").is_empty());
}

#[test]
fn a_value_inside_an_expression_takes_two_letters() {
    let p = desk();
    for marked in [
        "/a {pick(r|",
        "/a {pick(1, r|",
        "/a {2 * r|",
        "/a {2*r|",
        "/a {(r|",
        "/a { r|",
    ] {
        assert!(shown(&p, marked).is_empty(), "{marked}");
        let two = marked.replace("r|", "ro|");
        assert_eq!(shown(&p, &two), ["round("], "{two}");
    }
    // A minus may stand before a value: a read, or a call.
    for marked in [
        "/a {-ro|",
        "/a {2 * -ro|",
        "/a {2*-ro|",
        "/a {pick(1, - ro|",
    ] {
        assert_eq!(shown(&p, marked), ["round("], "{marked}");
    }
    assert_eq!(shown(&p, "/a {2 * -su|"), ["surface."]);
    assert_eq!(shown(&p, "/a {-surface.|"), shown(&p, "/a {1 - surface.|"));
    for (marked, row, line) in [
        ("/a {-su|", "surface.", "/a {-surface."),
        ("/a {-surface.ti|}", "tilt", "/a {-surface.tilt}"),
        ("/a {2 * -surface.ti|}", "tilt", "/a {2 * -surface.tilt}"),
    ] {
        assert_eq!(taken(&p, marked, row).replace('|', ""), line);
    }
    // Where no value can start, in text, and where what is typed is whole, nothing is.
    for marked in [
        "/a {|ro",
        "/a { |",
        "/a {pick(|",
        "/a {pick(1, |",
        "/a {round(|",
        "/a {hit.n ro|",
        "/a {pick(1..ro|",
        "/a {pick(0..3; ro|",
        "/a {pick(kick-ro|",
        "/a {pick(ro-1|",
        "/a {-|",
        "/a {--ro|",
        "/a {-1|}",
        "/a {pick(-kick-ro|",
        "-surface.|",
        "/a {pick(true|",
        "/a {round|(1)}",
        "/a {pick(\"ro|\")",
        "/a {pick(\"ro|",
        "/a {0.5|}",
        "/a {round(1)|}",
        "/a {round(1)}|",
        "/a ro|",
        "/a \"{ro|",
        "/a x{ro|",
        "/ro|",
        "/a {{ro|",
        "-- {ro|",
        "  -- surface.|",
        "-- s|",
        "|",
        "/|",
        "abs|",
        "",
    ] {
        if marked.contains('|') {
            assert!(shown(&p, marked).is_empty(), "{marked}");
        }
    }
    // After text that opens a quote or a brace and closes it, and before what follows.
    for marked in [
        "/a \"{\" {ro|",
        "/a {pick(\"}\", ro|",
        "/a {pick(1, 2)} {ro|} 5",
        "/{ro|}/on {pick(1, 2)}",
        "/a {pick(true, ro|",
    ] {
        assert_eq!(shown(&p, marked), ["round("], "{marked}");
    }
}

#[test]
fn a_scope_lists_what_the_track_holds_under_it() {
    let p = desk();
    let keys = [
        "tilt",
        "cut-off",
        "level.track",
        "level.on",
        "strobe",
        "look",
        "mode",
    ];
    assert_eq!(shown(&p, "/a {surface.|}"), keys);
    assert_eq!(shown(&p, "/a {target.|}"), keys);
    assert_eq!(shown(&p, "/a {1 - surface.|"), keys);
    assert_eq!(shown(&p, "surface.|"), keys);
    // An address takes no String.
    let mut address = keys.to_vec();
    address.retain(|key| *key != "look");
    assert_eq!(shown(&p, "/{surface.|}/on"), address);
    // A mix of numbers and names has no one type, so an argument can't read it.
    assert_eq!(shown(&p, "/a {var.|"), ["box", "side"]);
    assert_eq!(shown(&p, "/a {path.|"), ["box", "side"]);
    assert_eq!(shown(&p, "/{var.|}"), ["box", "side", "any"]);
    assert_eq!(shown(&p, "var.|"), ["box", "side", "any"]);
    assert_eq!(shown(&p, "/a {hit.|"), ["n"]);
    assert_eq!(shown(&p, "/a {clip.|"), ["phase", "beat"]);
    assert_eq!(shown(&p, "/a {set.|"), ["beat", "tempo"]);
    assert!(shown(&p, "/a {track.|").is_empty());
    assert!(shown(&p, "/a {mixer.|").is_empty());
    // By key, by the name shown, by a later part of the key: what begins with it comes first.
    assert_eq!(shown(&p, "/a {surface.le|"), ["level.track", "level.on"]);
    assert_eq!(shown(&p, "/a {surface.Fil|"), ["cut-off"]);
    assert_eq!(shown(&p, "/a {surface.off|"), ["cut-off"]);
    assert_eq!(shown(&p, "/a {surface.t|"), ["tilt", "level.track"]);
    assert!(shown(&p, "/a {surface.x|").is_empty());
    // The whole word counts, wherever the caret is in it, and none before the dot.
    assert_eq!(shown(&p, "/a {surface.|le}"), ["level.track", "level.on"]);
    assert!(shown(&p, "/a {surf|ace.le}").is_empty());
    assert!(shown(&p, "/a {surface.le |").is_empty());
}

#[test]
fn what_is_offered_resolves_and_what_resolves_is_offered() {
    for p in [desk(), layers("Layer A", "Layer B"), layers("Twin", "Twin")] {
        let track = &p.tracks[0];
        for (marked, side) in [
            ("/a {surface.|", Side::Braces(Place::Argument)),
            ("/{surface.|", Side::Braces(Place::Address)),
            ("surface.|", Side::Left),
            ("/a {var.|", Side::Braces(Place::Argument)),
            ("/{var.|", Side::Braces(Place::Address)),
            ("var.|", Side::Left),
        ] {
            let (_, found) = at(&p, marked);
            let offers = found.map_or(Vec::new(), |found| found.offers);
            for offer in &offers {
                let resolved = track.resolve_read(&p.definitions, offer.reference().unwrap());
                assert_eq!(
                    resolved.is_ok(),
                    offer.available,
                    "{marked} {}",
                    offer.inserts
                );
            }
            // Every reference a track of these could be asked for, spelled each way.
            let mut asked = Vec::new();
            for surface in track.surfaces(&p.definitions) {
                for parameter in surface.parameters() {
                    let whole = Reference::new(parameter.key.clone(), None);
                    let several = parameter.fields.len() > 1;
                    let each = parameter
                        .fields
                        .iter()
                        .map(|f| Reference::new(parameter.key.clone(), Some(f.key.clone())));
                    let spelled: Vec<_> = if several { each.collect() } else { vec![whole] };
                    for reference in spelled {
                        asked.push(reference.on_surface(&surface.device.name));
                        asked.push(reference);
                    }
                }
                asked.extend(
                    surface
                        .variables()
                        .iter()
                        .map(|v| Reference::variable(&v.name)),
                );
            }
            asked.retain(|reference| reference.is_variable() == marked.contains("var"));
            for reference in asked {
                let Ok(resolved) = track.resolve_read(&p.definitions, &reference) else {
                    continue;
                };
                let ty = resolved.read_type();
                let taken = match side {
                    Side::Left => true,
                    Side::Right | Side::Braces(Place::Argument) => ty != ReadType::Mixed,
                    Side::Braces(Place::Address) => ty != ReadType::Argument(FieldType::String),
                };
                // Either spelling of the one read counts.
                let offered = offers.iter().filter_map(Offer::reference).any(|offered| {
                    offered.parameter == reference.parameter && offered.field == reference.field
                });
                assert_eq!(offered, taken, "{marked} {}", reference.text());
            }
        }
    }
}

#[test]
fn taking_a_row_types_it_in_place_of_the_word_and_leaves_the_caret_after_it() {
    let p = desk();
    for (marked, row, line) in [
        ("/a {|", "surface.", "/a {surface.|"),
        ("/a {|} 5", "hit.n", "/a {hit.n|} 5"),
        ("/a {ro|}", "round(", "/a {round(|}"),
        (
            "/a {surface.lev|} 1",
            "level.track",
            "/a {surface.level.track|} 1",
        ),
        (
            "/a {surface.l|ev * 2}",
            "level.on",
            "/a {surface.level.on| * 2}",
        ),
        ("/a {target.|}", "tilt", "/a {target.tilt|}"),
        ("/a {1 - clip.|", "beat", "/a {1 - clip.beat|"),
        ("s|", "surface.", "surface.|"),
        ("surface.ti| += 1", "tilt", "surface.tilt| += 1"),
        ("var.s|", "side", "var.side|"),
        ("surface.look = wa|", "warm", "surface.look = warm|"),
        ("surface.look = 1|", "\"1/4\"", "surface.look = \"1/4\"|"),
        ("surface.look = |", "\"hit.n\"", "surface.look = \"hit.n\"|"),
        ("/a {surface(\"D|", "Desk", "/a {surface(\"Desk\").|"),
        (
            "/a {surface(\"|\").tilt}",
            "Desk",
            "/a {surface(\"Desk\").|tilt}",
        ),
        (
            "/a {surface(\"Desk\").ti|}",
            "tilt",
            "/a {surface(\"Desk\").tilt|}",
        ),
        ("surface(\"|", "Desk", "surface(\"Desk\").|"),
    ] {
        assert_eq!(taken(&p, marked, row), line, "{marked}");
    }
}

#[test]
fn a_name_that_is_typed_whole_closes_the_list_unless_a_longer_one_begins_so() {
    let p = desk();
    for marked in [
        "/a {surface.tilt|}",
        "/a {hit.n|}",
        "/a {clip.beat|}",
        "var.side|",
        "surface.look = still|",
        "surface.strobe = true|",
        "surface.strobe = false|",
        "/a {pi()|}",
    ] {
        assert!(shown(&p, marked).is_empty(), "{marked}");
    }
    let lit = |marked: &str| {
        let (line, found) = at(&p, marked);
        let found = found.unwrap();
        let first = found.offers[found.first].shown.clone();
        (first, found.is_typed(&line, found.first))
    };
    // The one typed is lit, wherever it stands in the list, so Return finds nothing to change.
    assert_eq!(lit("surface.look = warm|"), ("warm".into(), true));
    assert_eq!(lit("surface.look = war|"), ("warm".into(), false));
    assert_eq!(shown(&p, "surface.mode = 1|"), ["10", "1"]);
    assert_eq!(lit("surface.mode = 1|"), ("1".into(), true));
}

#[test]
fn a_setter_offers_what_a_setter_takes() {
    let p = desk();
    // At a line's start, the two things it may write, from the first letter.
    assert_eq!(shown(&p, "s|"), ["surface."]);
    assert_eq!(shown(&p, "  v|"), ["var."]);
    for marked in [
        "h|",
        "c|",
        "r|",
        "hit.|",
        "clip.|",
        "surface.tilt |",
        "surface.tilt + s|",
    ] {
        assert!(shown(&p, marked).is_empty(), "{marked}");
    }
    let looks = ["still", "warm", "warmer", "\"1/4\"", "\"hit.n\""];
    for marked in [
        "surface.look =|",
        "surface.look = |",
        "surface.look |= 1",
        "target.look=|",
    ] {
        let expected = if marked.contains("|=") {
            &[][..]
        } else {
            &looks[..]
        };
        assert_eq!(shown(&p, marked), expected, "{marked}");
    }
    // The values first, then the names, as inside braces.
    assert_eq!(shown(&p, "surface.look = st|"), ["still", "step("]);
    // By the label its control shows, too.
    assert_eq!(shown(&p, "surface.mode = of|"), ["10"]);
    assert_eq!(shown(&p, "var.side = |"), ["left", "right"]);
    assert_eq!(shown(&p, "var.any = |"), ["0", "1", "2", "3", "main"]);
    // One range is a number box, with no list of its own, and a step takes a number.
    let all = NAMES.len();
    for marked in [
        "var.box = |",
        "surface.tilt = |",
        "surface.look += |",
        "surface.nope = |",
    ] {
        assert_eq!(shown(&p, marked).len(), all, "{marked}");
    }
    assert_eq!(shown(&p, "surface.tilt = 1 - su|"), ["surface."]);
    assert_eq!(shown(&p, "surface.tilt = h|"), ["hit.n"]);
    for marked in [
        "surface.tilt == |",
        "surface.tilt = {|",
        "surface.tilt = 0.5|",
        "surface.look = \"wa|",
    ] {
        assert!(shown(&p, marked).is_empty(), "{marked}");
    }
    let (_, found) = at(&p, "surface.look = |");
    assert_eq!(found.unwrap().sets.unwrap().text(), "surface.look");
}

#[test]
fn two_surfaces_stand_under_their_names_and_name_the_key_both_have() {
    let p = layers("Layer A", "Say \"B\"");
    let (_, found) = at(&p, "/a {surface.|");
    let found = found.unwrap();
    let rows: Vec<_> = found
        .offers
        .iter()
        .map(|offer| {
            (
                offer.group.unwrap(),
                offer.inserts.as_str(),
                offer.shown.as_str(),
            )
        })
        .collect();
    assert_eq!(found.groups, ["Layer A", "Say \"B\""]);
    assert_eq!(
        rows,
        [
            (
                0,
                "surface(\"Layer A\").opacity",
                "surface(\"Layer A\").opacity"
            ),
            (0, "surface.blend", "blend"),
            (
                1,
                "surface(\"Say \\\"B\\\"\").opacity",
                "surface(\"Say \\\"B\\\"\").opacity"
            ),
            (1, "surface.gain", "gain"),
        ]
    );
    // The Surface with the best answer comes first.
    let (_, found) = at(&p, "/a {surface.ga|");
    let found = found.unwrap();
    assert_eq!((found.groups.len(), found.offers.len()), (1, 1));
    // A Surface that is named already offers its own keys, bare.
    assert_eq!(
        shown(&p, "/a {surface(\"Layer A\").|"),
        ["opacity", "blend"]
    );
    assert_eq!(shown(&p, "/a {surface(\"|"), ["Layer A", "Say \"B\""]);
    assert_eq!(
        taken(&p, "/a {surface(\"Say|", "Say \"B\""),
        "/a {surface(\"Say \\\"B\\\"\").|"
    );
    assert!(shown(&p, "/a {surface(\"Layer C\").|").is_empty());
    // Two that share a name can't be told apart: their rows stay, and can't be taken.
    let p = layers("Twin", "Twin");
    let (line, found) = at(&p, "/a {surface.|");
    let found = found.unwrap();
    let can: Vec<_> = found.offers.iter().map(|offer| offer.available).collect();
    assert_eq!(can, [false, true, false, true]);
    assert_eq!(found.first, 1);
    assert_eq!(found.take(&line, 0), None);
    let (_, found) = at(&p, "/a {var.|");
    let can: Vec<_> = found.unwrap().offers.iter().map(|o| o.available).collect();
    assert_eq!(can, [false, true, false]);
}

#[test]
fn every_caret_in_any_text_is_answered_without_a_panic() {
    let p = layers("Layer A", "Größe");
    let line = "abs /ü{surface(\"Größe\").op}/x \"é{\" {pick(\"ß\", ro; ü)} {surface(\"G";
    for text in [
        line,
        "surface(\"Größe\").x = ü\"é",
        "{",
        "/{",
        "{}",
        "=",
        " = ",
        "\"",
        "s=\"",
    ] {
        for end in (0..=text.len()).filter(|end| text.is_char_boundary(*end)) {
            for caret in 0..=end {
                let _ = p.tracks[0].completion(&p.definitions, &text[..end], caret);
            }
        }
    }
}

/// A set of many parameters answers a key press well inside a frame: 5 000 rows are listed once, and
/// what a name needs of the rest is looked up, not searched for. A bound for a build with no
/// optimising, many times what it takes.
#[test]
fn a_surface_of_thousands_of_parameters_is_listed_in_one_pass() {
    let mut p = Project::default();
    let mut track = Track::new(TrackId(1), "Layer", 1);
    for id in [1, 2] {
        let keys = (0..2_500)
            .map(|n| parameter(&format!("key-{n}"), "", vec![number("v")]))
            .collect();
        add_surface(&mut p, &mut track, id, &format!("Desk {id}"), keys);
    }
    p.tracks.push(track);
    let begun = std::time::Instant::now();
    let (_, found) = at(&p, "/a {surface.k|");
    assert_eq!(found.unwrap().offers.len(), 5_000);
    assert!(begun.elapsed().as_millis() < 1_000, "{:?}", begun.elapsed());
}

#[test]
fn an_argument_with_no_name_reads_as_the_surfaces_face_names_it() {
    let named = |name: &str| {
        let mut field = number("track");
        field.name = name.into();
        field
    };
    let shown = |fields: Vec<FieldDef>| -> Vec<String> {
        let mut p = Project::default();
        let mut track = Track::new(TrackId(1), "Layer", 1);
        let keys = vec![parameter("level", "Level", fields)];
        add_surface(&mut p, &mut track, 1, "Desk", keys);
        set_variables(&mut track, 1, &[("box", "0..48")]);
        p.tracks.push(track);
        let (_, found) = at(&p, "/a {surface.l|");
        let offers = found.unwrap().offers;
        let name = |offer: Offer| match offer.kind {
            OfferKind::Parameter { name, .. } => name,
            other => panic!("{other:?}"),
        };
        offers.into_iter().map(name).collect()
    };
    assert_eq!(shown(vec![number("v")]), ["Level"]);
    // Two controls on the face: it labels the second `Arg 2`.
    let both = vec![named("Track"), number("v")];
    assert_eq!(shown(both), ["Level · Track", "Level · Arg 2"]);
    // The first follows a variable and has no control: the face says Level alone.
    let mut follows = named("Track");
    follows.variable = Some("box".into());
    assert_eq!(shown(vec![follows, number("v")]).last().unwrap(), "Level");
}
