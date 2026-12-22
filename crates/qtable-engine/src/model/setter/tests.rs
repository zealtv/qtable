//! What a setter line may say, and what its value does to each kind of control.
use super::*;

fn field(ty: FieldType, control: Control, range: Option<[f64; 2]>) -> FieldDef {
    let mut field = FieldDef::new(FieldKey("v".into()), ty, true);
    field.control = control;
    field.range = range;
    field
}

fn choice(values: &[OscArgument]) -> FieldDef {
    let mut field = field(FieldType::of(&values[0]), Control::Enum, None);
    field.default = values[0].clone();
    field.options = values
        .iter()
        .map(|value| EnumOption {
            label: String::new(),
            value: value.clone(),
        })
        .collect();
    field
}

fn names(names: &[&str]) -> FieldDef {
    let names: Vec<_> = names
        .iter()
        .map(|name| OscArgument::String((*name).into()))
        .collect();
    choice(&names)
}

/// A track whose Surface has `gain` (a Float, 0 to 1), `count` (an Int, 0 to 8), `strobe` (a
/// Toggle), `blend` (an Enum of names), `rate` (one of Ints), the two arguments `pos.x` and
/// `pos.y`, and the path variables `box` (0 to 48), `down` (8 to 0) and `side` (names).
fn project() -> Project {
    let mut p = Project::default();
    let mut track = Track::new(TrackId(1), "Layer", 1);
    let surface = track.first_surface_mut_or_insert(&mut p.definitions, || DeviceId(1));
    let number = |ty, range| field(ty, Control::Slider, Some(range));
    let mut x = number(FieldType::Float, [0.0, 1.0]);
    let mut y = x.clone();
    (x.key, y.key) = (FieldKey("x".into()), FieldKey("y".into()));
    let parameters = [
        ("gain", vec![number(FieldType::Float, [0.0, 1.0])]),
        ("count", vec![number(FieldType::Int, [0.0, 8.0])]),
        (
            "strobe",
            vec![field(FieldType::Bool, Control::Toggle, None)],
        ),
        ("blend", vec![names(&["normal", "screen", "add"])]),
        ("rate", vec![choice(&[1, 2, 4].map(OscArgument::Int))]),
        ("pos", vec![x, y]),
    ];
    surface
        .into_definition()
        .parameters
        .extend(parameters.map(|(key, fields)| ParameterDef {
            key: EntryKey(key.into()),
            name: String::new(),
            path: OscAddress::Relative(format!("/{key}")),
            fields,
            send_mode: SendMode::Continuous,
            description: String::new(),
            source: None,
        }));
    let DeviceKind::Surface(surface) = &mut track.device_mut(DeviceId(1)).unwrap().kind else {
        panic!("a Surface")
    };
    surface.variables = [("box", "0..48"), ("down", "8..0"), ("side", "left, right")]
        .map(|(name, values)| {
            let values = VariableValues::parse(values).unwrap();
            PathVariable::new(VariableKey(name.into()), name, values)
        })
        .to_vec();
    p.tracks.push(track);
    p.seed_values();
    p
}

fn refusal(line: &str) -> String {
    MessageBlock::parse(line).expect_err(line).0
}

#[test]
fn a_setter_reads_back_as_typed() {
    for (typed, text) in [
        ("surface.gain = 0.5", "surface.gain = 0.5"),
        ("  surface.gain+=0.1 ", "surface.gain += 0.1"),
        ("surface.gain-=0.1", "surface.gain -= 0.1"),
        ("surface.gain *= -0.5", "surface.gain *= -0.5"),
        ("surface.gain /= 2", "surface.gain /= 2"),
        ("target.pos.y = 1", "target.pos.y = 1"),
        ("surface.blend = screen", "surface.blend = screen"),
        ("surface.strobe = true", "surface.strobe = true"),
        ("path.box = 12", "path.box = 12"),
        (
            "surface.gain = 1 - surface.gain",
            "surface.gain = 1 - surface.gain",
        ),
        (
            "surface.gain += rand(-0.1, 0.1)",
            "surface.gain += rand(-0.1, 0.1)",
        ),
        ("surface.gain = hit.n / 8", "surface.gain = hit.n / 8"),
        ("surface.gain = 1/4", "surface.gain = 1/4"),
        (
            "surface.strobe = not(surface.strobe)",
            "surface.strobe = not(surface.strobe)",
        ),
        // A name may hold what ends a line's left side, or what braces are, outside quotes.
        (
            r#"surface("A = {B}").gain+=1"#,
            r#"surface("A = {B}").gain += 1"#,
        ),
        (
            "surface.gain = surface.pos.x",
            "surface.gain = surface.pos.x",
        ),
    ] {
        let block = MessageBlock::parse(typed).unwrap_or_else(|e| panic!("{typed}: {e}"));
        assert!(
            matches!(block.lines[..], [MessageLine::Setter(_)]),
            "{typed}"
        );
        assert_eq!(block.text(), text);
        assert_eq!(MessageBlock::parse(text).unwrap(), block);
    }
    // Among messages and comments, one line each.
    let text = "-- next cue\nsurface.count += 1\n/cue/go {surface.count}";
    let block = MessageBlock::parse(text).unwrap();
    assert_eq!(block.text(), text);
    let places = |lines: Vec<usize>| lines;
    assert_eq!(places(block.setters().map(|(i, _)| i).collect()), [1]);
    assert_eq!(places(block.messages().map(|(i, _)| i).collect()), [2]);
    let named: Vec<_> = block.references().map(Reference::text).collect();
    assert_eq!(named, ["surface.count", "surface.count"]);
}

#[test]
fn a_setter_stores_as_its_text() {
    let line = MessageLine::Setter(Box::new(Setter::parse("surface.gain+=0.1").unwrap()));
    let stored = ron::to_string(&line).unwrap();
    assert_eq!(stored, r#"Setter("surface.gain += 0.1")"#);
    assert_eq!(ron::from_str::<MessageLine>(&stored).unwrap(), line);
    assert!(ron::from_str::<MessageLine>(r#"Setter("/a 1")"#).is_err());
}

/// A line that sets `surface.blend` to the String `text`, as a set holds it.
fn setting(text: &str) -> MessageBlock {
    let mut setter = Setter::parse("surface.blend = screen").unwrap();
    setter.value = MessageArgument::String(text.into());
    MessageBlock {
        lines: vec![MessageLine::Setter(Box::new(setter))],
    }
}

/// `block` read back from its text, alone and above another line, and from a file. The reason
/// where one of them fails or gives something else.
fn read_back(block: &MessageBlock) -> Result<(), String> {
    let text = block.text();
    let held = |read: ModelResult<MessageBlock>, wanted: &MessageBlock| match read {
        Ok(read) if read == *wanted => Ok(()),
        Ok(read) => Err(format!("{text} read back as {read:?}")),
        Err(error) => Err(format!("{text}: {error}")),
    };
    held(MessageBlock::parse(&text), block)?;
    let mut above = block.clone();
    above
        .lines
        .extend(MessageBlock::parse("/a 1").unwrap().lines);
    held(MessageBlock::parse(&format!("{text}\n/a 1")), &above)?;
    let stored = ron::to_string(&block.lines[0]).unwrap();
    let line = ron::from_str(&stored).map_err(|error| format!("{stored}: {error}"))?;
    held(Ok(MessageBlock { lines: vec![line] }), block)
}

/// A setter stores as its text, so text on its right side keeps its quotes wherever the bare words
/// would read as something else, or as nothing: a set that holds it opens again.
#[test]
fn text_on_the_right_side_keeps_the_quotes_it_needs() {
    for (name, written) in [
        ("a=b", r#""a=b""#),
        ("a(b", r#""a(b""#),
        ("a,b", r#""a,b""#),
        ("0..5", r#""0..5""#),
        ("Path.A", r#""Path.A""#),
        ("track.1", r#""track.1""#),
        ("1/4", r#""1/4""#),
        ("2-1", r#""2-1""#),
        ("hit.n", r#""hit.n""#),
        ("surface.gain", r#""surface.gain""#),
        ("rand(0,1)", r#""rand(0,1)""#),
        ("pi()", r#""pi()""#),
        ("true", r#""true""#),
        ("1", r#""1""#),
        ("", r#""""#),
        (r#"a "b\c"#, r#""a \"b\\c""#),
        ("screen", "screen"),
        ("soft-light", "soft-light"),
        ("not", "not"),
    ] {
        let block = setting(name);
        let text = format!("surface.blend = {written}");
        assert_eq!(block.text(), text, "{name}");
        read_back(&block).unwrap();
        assert_eq!(MessageBlock::parse(&text).unwrap(), block, "{name}");
    }
}

/// The same for any text: every run of up to three of the pieces that mean something to a setter,
/// a message or a file.
#[test]
fn any_text_on_the_right_side_reads_back() {
    const PIECES: [&str; 25] = [
        "a", "1", ".", "..", "=", "+", "-", "*", "/", "%", "(", ")", ",", ";", "{", "}", "\"",
        "\\", " ", "\n", "é", "pi", "true", "hit.n", "abs",
    ];
    let mut texts = vec![String::new()];
    let mut from = 0;
    for _ in 0..3 {
        let to = texts.len();
        for at in from..to {
            for piece in PIECES {
                texts.push(format!("{}{piece}", texts[at]));
            }
        }
        from = to;
    }
    let wrong: Vec<_> = texts
        .iter()
        .filter_map(|text| read_back(&setting(text)).err())
        .collect();
    let first = &wrong[..wrong.len().min(20)];
    assert!(wrong.is_empty(), "{} wrong: {first:#?}", wrong.len());
}

#[test]
fn a_refused_setter_says_what_to_type() {
    for (line, says) in [
        ("hit.n = 1", "hit.n can't be set"),
        ("clip.phase = 0", "clip.phase can't be set"),
        ("clip.beat += 1", "clip.beat can't be set"),
        ("set.beat = 0", "set.beat can't be set"),
        ("set.tempo = 120", "set.tempo can't be set"),
        (
            "gain = 0.5",
            "a setter starts with what it sets: surface.gain = …",
        ),
        (
            "surface.gain",
            "a setter needs an = and a value: surface.gain = 0.5",
        ),
        (
            "surface.gain++",
            "a setter needs an = and a value: surface.gain = 0.5",
        ),
        ("surface.gain =", "surface.gain = needs a value after it"),
        ("surface.gain == 1", "one = sets a value: surface.gain = …"),
        (
            "surface.gain = {surface.pos.x}",
            "a setter takes no braces: surface.gain = surface.pos.x",
        ),
        (
            "{surface.gain} = 1",
            "a setter takes no braces: surface.gain = 1",
        ),
        (
            "surface.gain = surface.pos.x = 1",
            "a line sets one value; type each setter on its own line",
        ),
        (
            "surface.gain + 1 = 2",
            "a setter sets one value, and surface.gain + 1 works one out",
        ),
        (
            "surface.gain = 0..3",
            "a set needs a function round it: pick(0..3)",
        ),
        (
            "/level {surface.gain += 0.1}",
            "a setter needs a line of its own: surface.gain += 0.1",
        ),
        (
            "/{path.box=3}/on",
            "a setter needs a line of its own: path.box = 3",
        ),
        (
            "/level {surface.gain +=}",
            "a setter needs a line of its own: surface.gain +=",
        ),
        // What can't be set anywhere, and a comparison, are no setters in the wrong place.
        ("/level {hit.n = 1}", ""),
        ("/level {surface.gain == 1}", ""),
    ] {
        let refused = refusal(line);
        assert!(
            if says.is_empty() {
                !refused.is_empty() && !refused.contains("a line of its own")
            } else {
                refused == says
            },
            "{line}: {refused}"
        );
    }
    let block = "/a 1\nhit.n = 1";
    assert_eq!(refusal(block), "Line 2: hit.n can't be set");
    assert_eq!(refusal("a 1"), "A message starts with its address: /path");
}

fn set(p: &Project, line: &str, own: f64) -> Option<f64> {
    let setter = Setter::parse(line).unwrap();
    let given = setter
        .value()
        .evaluate(&Draw::default(), &no_references)
        .unwrap();
    p.tracks[0]
        .resolve_setter(&p.definitions, setter.target())
        .unwrap()
        .value(setter.assign(), own, &given)
}

#[test]
fn each_control_takes_a_value_in_its_own_way() {
    let p = project();
    for (line, own, expected) in [
        // A number: worked on its own value, and clamped.
        ("surface.gain = 0.25", 1.0, Some(0.25)),
        ("surface.gain = 7", 0.0, Some(1.0)),
        ("surface.gain += 0.5", 0.25, Some(0.75)),
        ("surface.gain += 0.5", 0.75, Some(1.0)),
        ("surface.gain -= 0.5", 0.25, Some(0.0)),
        ("surface.gain *= 0.5", 0.5, Some(0.25)),
        ("surface.gain /= 2", 0.5, Some(0.25)),
        ("surface.gain /= 0", 0.5, None),
        ("surface.count += 1", 8.0, Some(8.0)),
        // A Toggle: any number but 0 is on, and it counts as 0 and 1.
        ("surface.strobe = true", 0.0, Some(1.0)),
        ("surface.strobe = false", 1.0, Some(0.0)),
        ("surface.strobe = 0", 1.0, Some(0.0)),
        ("surface.strobe = -2", 0.0, Some(1.0)),
        ("surface.strobe += 1", 0.0, Some(1.0)),
        ("surface.strobe += 1", 1.0, Some(1.0)),
        ("surface.strobe -= 1", 0.0, Some(0.0)),
        // An Enum: a value of an option, or steps that stop at the ends.
        ("surface.blend = screen", 0.0, Some(1.0)),
        ("surface.blend = multiply", 0.0, None),
        ("surface.blend += 1", 1.0, Some(2.0)),
        ("surface.blend += 1", 2.0, Some(2.0)),
        ("surface.blend -= 5", 2.0, Some(0.0)),
        ("surface.rate = 4", 0.0, Some(2.0)),
        ("surface.rate = 4.0", 0.0, Some(2.0)),
        ("surface.rate = 3", 0.0, None),
        // A path variable: one range is a number box, any other set a choice.
        ("path.box = 12", 0.0, Some(12.0)),
        ("path.box = 99", 0.0, Some(48.0)),
        ("path.box -= 1", 0.0, Some(0.0)),
        ("path.box += 1", 12.0, Some(13.0)),
        ("path.side = right", 0.0, Some(1.0)),
        ("path.side = up", 0.0, None),
        ("path.side += 1", 0.0, Some(1.0)),
        // Its control counts from 8 down: 3 is its sixth.
        ("path.down = 3", 0.0, Some(5.0)),
        ("path.down += 1", 5.0, Some(4.0)),
    ] {
        assert_eq!(set(&p, line, own), expected, "{line} from {own}");
    }
}

#[test]
fn a_setter_names_its_control_as_the_value_seam_does() {
    let mut p = project();
    let lines = "surface.pos.y = 1\npath.box = 2\nsurface.gone = 1\nsurface.pos.y += 1";
    let lane = MessageLane::parse(MessageKey("m1".into()), lines).unwrap();
    let mut clip = Clip::new(ClipId(1), "c", BeatTime(960), LIVE_CLIP_PALETTE[0]).unwrap();
    clip.lanes.push(Lane::Message(lane));
    p.tracks[0].slots[0].clip = Some(clip);
    let targets = p.setter_targets();
    let keys: Vec<_> = targets
        .iter()
        .map(|t| (t.parameter.key.0.as_str(), t.field.0.as_str()))
        .collect();
    assert_eq!(keys, [("pos", "y"), (TARGET_PATH, "box")]);
    assert!(targets.iter().all(|target| p.field(target).is_some()));
}

#[test]
fn a_setter_its_control_cannot_take_is_told_why() {
    let p = project();
    let stranded = |line: &str| {
        p.tracks[0]
            .setter_strands(&p.definitions, &Setter::parse(line).unwrap())
            .map(|(_, why)| why.to_string())
    };
    for line in [
        "surface.gain = surface.count / 8",
        "surface.strobe = surface.strobe",
        "surface.strobe = not(surface.strobe)",
        "surface.strobe = not(surface.gain)",
        "surface.blend = surface.blend",
        "surface.blend = pick(normal, screen)",
        "surface.rate = 1 + 1",
        "path.box = surface.count",
        "path.side = left",
    ] {
        assert_eq!(stranded(line), None, "{line}");
    }
    for (line, says) in [
        ("surface.gain = screen", "surface.gain takes a number"),
        ("surface.gain = true", "surface.gain takes a number"),
        (
            "surface.strobe = on",
            "surface.strobe takes true or false, or a number (0 is off)",
        ),
        ("surface.blend = 1", "surface.blend takes one of its names"),
        (
            "surface.rate = fast",
            "surface.rate takes one of its numbers",
        ),
        ("surface.blend += screen", "+= takes a number of steps"),
        (
            "surface.blend *= 2",
            "surface.blend is a choice: = takes one of its values, and += and -= step through them",
        ),
        ("path.box = left", "path.box takes a number"),
        ("path.side = 1", "path.side takes one of its names"),
        ("surface.gain = surface.gone", ""),
        ("surface.gone = 1", ""),
    ] {
        let why = stranded(line).unwrap_or_else(|| panic!("{line} stands"));
        assert!(says.is_empty() || why == says, "{line}: {why}");
    }
}

#[test]
fn a_renamed_path_variable_is_renamed_on_both_sides() {
    let block = "path.box = path.box + 1\npath.box-2 = 1\n/{path.box}/go";
    let block = MessageBlock::parse(block).unwrap();
    let renaming = |old: &str, new: &str| {
        let (old, new) = (Reference::variable(old), Reference::variable(new));
        block.renaming_reads(&|read| (*read == old).then(|| new.clone()))
    };
    let renamed = renaming("box", "tile").unwrap().unwrap();
    assert_eq!(
        renamed.text(),
        "path.tile = path.tile + 1\npath.box-2 = 1\n/{path.tile}/go"
    );
    assert!(renaming("side", "edge").unwrap().is_none());
}

/// `stored` reads what is stored and `at` a control number; the two agree, for a parameter and for
/// a variable of any shape, at each of its values and before one is chosen.
#[test]
fn a_read_at_its_stored_number_gives_its_stored_value() {
    let mut p = project();
    let check = |p: &Project, name: &str| {
        let expression = Expression::parse(name, Place::Argument).unwrap();
        let read = p.tracks[0]
            .resolve_read(&p.definitions, expression.reference().unwrap())
            .unwrap();
        let number = match &read {
            ResolvedRead::Parameter(resolved) => resolved.stored(),
            ResolvedRead::Variable(resolved) => resolved.variable.control_number(),
        };
        assert_eq!(read.at(number), read.stored(), "{name} at {number}");
        assert!(read.stored().value.is_some());
    };
    for name in [
        "surface.gain",
        "surface.count",
        "surface.strobe",
        "surface.blend",
    ] {
        check(&p, name);
    }
    for (at, name) in ["path.box", "path.down", "path.side"]
        .into_iter()
        .enumerate()
    {
        check(&p, name);
        let values = p.tracks[0].devices[0].surface().unwrap().variables[at]
            .values
            .clone();
        for number in 0..=values.bounds().1 as u32 {
            let value = values.quantise(f64::from(number));
            let surface = p.tracks[0].devices[0].surface_mut().unwrap();
            surface.variables[at].set_current(value);
            check(&p, name);
        }
    }
}
