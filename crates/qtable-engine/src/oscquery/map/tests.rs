//! The mapping beyond the paired fixture cases (`tests/oscquery_map_fixtures.rs`): the packets
//! imported entries send, byte for byte; numeric endpoint rounding; model validation across many
//! generated forms; and the policies no fixture reaches.

use rosc::encoder::encode;
use rosc::{OscMessage, OscPacket};

use super::*;
use crate::model::{
    BeatTime, ColourControl, ColourSize, Control, DeviceId, Event, EventRef, FieldType,
    JointControl, JointKind, JointLane, OscArgument, RangeEnd, SeedSource, SurfaceValues,
};
use crate::sender::{event_packet, osc_type};

fn endpoint() -> Endpoint {
    Endpoint::new("receiver.local", 9000)
}

fn tree(text: &str) -> SourceTree {
    SourceTree::parse(text, 64).unwrap_or_else(|e| panic!("{e}"))
}

fn info(text: &str) -> HostInfo {
    HostInfo::parse(text, 64).unwrap_or_else(|e| panic!("{e}"))
}

fn with(text: &str, overrides: &[CategoryOverride]) -> Mapping {
    map(&tree(text), Some(&info("{}")), &endpoint(), overrides, &[])
}

fn mapped(text: &str) -> Mapping {
    with(text, &[])
}

/// Every overload in `text`, ticked: what the import made of them unasked before 2026-12-09.
fn every_overload(text: &str) -> Vec<FormChoice> {
    let tree = tree(text);
    let mut ticked = Vec::new();
    let mut stack = vec![&tree.root];
    while let Some(node) = stack.pop() {
        if let Some(path) = node.full_path() {
            for overload in node.overloads().unwrap_or_default() {
                if let Some(tag) = overload.type_tag() {
                    ticked.push(tick(path, tag));
                }
            }
        }
        stack.extend(node.contents().unwrap_or_default().iter().map(|(_, c)| c));
    }
    ticked
}

fn tick(path: &str, form: &str) -> FormChoice {
    FormChoice {
        full_path: path.into(),
        form: form.into(),
    }
}

/// What became of each form at `path`, in the forms list.
fn statuses(mapping: &Mapping, path: &str) -> Vec<FormStatus> {
    let at = (mapping.forms.iter())
        .find(|at| at.path == path)
        .unwrap_or_else(|| panic!("no forms listed at {path}"));
    at.forms.iter().map(|f| f.status).collect()
}

/// `text` mapped with every overload ticked.
fn all_forms(text: &str) -> Mapping {
    map(
        &tree(text),
        Some(&info("{}")),
        &endpoint(),
        &[],
        &every_overload(text),
    )
}

/// A root holding `children`, each `"name": {node}` with its FULL_PATH filled in as `/name`.
fn root(children: &[(&str, &str)]) -> String {
    let members: Vec<String> = children
        .iter()
        .map(|(name, body)| format!(r#""{name}":{{"FULL_PATH":"/{name}",{body}}}"#))
        .collect();
    format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{{}}}}}"#,
        members.join(",")
    )
}

fn skipped(mapping: &Mapping) -> Vec<(&str, &str)> {
    mapping
        .skipped
        .iter()
        .map(|s| (s.path.as_str(), s.reason.code()))
        .collect()
}

fn notices(mapping: &Mapping) -> Vec<(&str, &str)> {
    mapping
        .notices
        .iter()
        .map(|n| (n.path.as_str(), n.code.code()))
        .collect()
}

fn parameter<'a>(mapping: &'a Mapping, key: &str) -> &'a ParameterDef {
    mapping
        .definition
        .parameters
        .iter()
        .find(|p| p.key.0 == key)
        .unwrap_or_else(|| panic!("no parameter {key} in {:?}", mapping.definition))
}

fn event<'a>(mapping: &'a Mapping, key: &str) -> &'a EventDef {
    mapping
        .definition
        .event(&EntryKey(key.into()))
        .unwrap_or_else(|| panic!("no event {key} in {:?}", mapping.definition))
}

fn keys(mapping: &Mapping) -> Vec<&str> {
    mapping
        .definition
        .parameters
        .iter()
        .map(|p| p.key.0.as_str())
        .chain(mapping.definition.events.iter().map(|e| e.key.0.as_str()))
        .collect()
}

// ---- The wire ----

/// What a hit of an imported event sends: the packet the scheduler builds, encoded.
fn hit_bytes(mapping: &Mapping, key: &str) -> Vec<u8> {
    let event = event(mapping, key);
    let hit = Event {
        position: BeatTime(0),
        definition: EventRef {
            device: DeviceId(1),
            key: event.key.clone(),
        }
        .into(),
        arguments: Vec::new(),
        variables: Default::default(),
        chance: Default::default(),
    };
    encode(&event_packet(
        &hit,
        event.trigger_encoding,
        event.path.text(),
    ))
    .unwrap()
}

/// What an imported parameter sends from its seeded current values, as streams build it.
fn parameter_bytes(mapping: &Mapping, key: &str) -> Vec<u8> {
    let parameter = parameter(mapping, key);
    let mut values = SurfaceValues::default();
    values.seed_all(&mapping.definition);
    let args = parameter
        .fields
        .iter()
        .map(|f| osc_type(&f.current_argument(values.get(&parameter.key, &f.key))))
        .collect();
    encode(&OscPacket::Message(OscMessage {
        addr: parameter.path.text().to_owned(),
        args,
    }))
    .unwrap()
}

#[test]
fn imported_triggers_and_booleans_go_on_the_wire_byte_for_byte() {
    let mapping = mapped(&root(&[
        ("bare", r#""TYPE":"","ACCESS":2"#),
        ("nil", r#""TYPE":"N","ACCESS":2"#),
        ("imp", r#""TYPE":"I","ACCESS":2"#),
        ("on", r#""TYPE":"T","ACCESS":3,"VALUE":true"#),
        ("off", r#""TYPE":"F","ACCESS":3"#),
        ("seen", r#""TYPE":"T","ACCESS":3,"VALUE":false"#),
        ("ton", r#""TYPE":"T","ACCESS":3"#),
        (
            "flag",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"VALUE":1"#,
        ),
    ]));
    // OSC strings are NUL-terminated and padded to four bytes: address, then the tag string.
    // An empty tag string is `,` alone; `N`, `I`, `T` and `F` carry no data bytes.
    assert_eq!(hit_bytes(&mapping, "bare"), b"/bare\0\0\0,\0\0\0");
    assert_eq!(hit_bytes(&mapping, "nil"), b"/nil\0\0\0\0,N\0\0");
    assert_eq!(hit_bytes(&mapping, "imp"), b"/imp\0\0\0\0,I\0\0");
    assert_eq!(parameter_bytes(&mapping, "on"), b"/on\0,T\0\0");
    // F with no VALUE seeds false from its tag; T with VALUE false is false, as observed.
    assert_eq!(parameter_bytes(&mapping, "off"), b"/off\0\0\0\0,F\0\0");
    assert_eq!(parameter_bytes(&mapping, "seen"), b"/seen\0\0\0,F\0\0");
    assert_eq!(parameter_bytes(&mapping, "ton"), b"/ton\0\0\0\0,T\0\0");
    // An int 0–1 is an Int Toggle: i 1, not T.
    assert_eq!(
        parameter_bytes(&mapping, "flag"),
        b"/flag\0\0\0,i\0\0\0\0\0\x01"
    );
}

// ---- Numeric endpoints ----

#[test]
fn float_bounds_round_inward_to_32_bit_values() {
    let mapping = mapped(&root(&[
        (
            "a",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0.1,"MAX":0.7},"VALUE":0.3"#,
        ),
        (
            "b",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MAX":1e39},"VALUE":0"#,
        ),
        ("c", r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":1e39}"#),
        (
            "d",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0.1,"MAX":0.1}"#,
        ),
        (
            "e",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0.5,"MAX":0.5},"VALUE":0.5"#,
        ),
        (
            "g",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":16777217,"MAX":16777219},"VALUE":16777218"#,
        ),
    ]));
    let range = |key| parameter(&mapping, key).fields[0].range.unwrap();
    // Each end is a 32-bit float on the inside of the bound the receiver gave.
    let [low, high] = range("a");
    assert_eq!(low, f64::from(0.1f32));
    assert!(low >= 0.1 && f64::from(low as f32) == low);
    assert_eq!(high, f64::from(0.7f32));
    assert!(high <= 0.7 && f64::from(high as f32) == high);
    // A maximum beyond the float range comes down to f32::MAX: the receiver gave it, so it is
    // not synthetic; the missing minimum is.
    let b = &parameter(&mapping, "b").fields[0];
    assert_eq!(b.range, Some([-f64::from(f32::MAX), f64::from(f32::MAX)]));
    assert_eq!(b.source.as_ref().unwrap().synthetic_bounds, [RangeEnd::Min]);
    // Neither 16777217 nor 16777219 is a float; the one float between them is 16777218, so
    // rounding leaves a constant: a one-option Enum.
    let g = &parameter(&mapping, "g").fields[0];
    assert_eq!(g.control, Control::Enum);
    assert_eq!(g.options[0].value, OscArgument::Float(16_777_218.0));
    // No float at or above 1e39; none between 0.1 and 0.1, since 0.1 is no float.
    assert_eq!(
        skipped(&mapping),
        [("/c", "invalid_bounds"), ("/d", "invalid_bounds")]
    );
    // An exact constant is a one-option Enum.
    let e = &parameter(&mapping, "e").fields[0];
    assert_eq!(e.control, Control::Enum);
    assert_eq!(e.options[0].value, OscArgument::Float(0.5));
    mapping.definition.validate().unwrap();
}

#[test]
fn one_bound_at_the_far_end_of_the_wire_type_leaves_one_value() {
    let mapping = mapped(&root(&[
        (
            "imax",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":2147483647},"VALUE":2147483647"#,
        ),
        (
            "imin",
            r#""TYPE":"i","ACCESS":2,"RANGE":{"MAX":-2147483648}"#,
        ),
        (
            "fmax",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":3.4028234e38},"VALUE":3.4028234e38"#,
        ),
        (
            "fmin",
            r#""TYPE":"f","ACCESS":2,"RANGE":{"MAX":-3.4028234e38}"#,
        ),
    ]));
    mapping.definition.validate().unwrap();
    let only = |field: &FieldDef| {
        assert_eq!(field.control, Control::Enum, "{field:?}");
        assert_eq!(field.options.len(), 1, "{field:?}");
        field.options[0].value.clone()
    };
    assert_eq!(
        only(&parameter(&mapping, "imax").fields[0]),
        OscArgument::Int(i32::MAX)
    );
    assert_eq!(
        only(&event(&mapping, "imin").fields[0]),
        OscArgument::Int(i32::MIN)
    );
    assert_eq!(
        only(&parameter(&mapping, "fmax").fields[0]),
        OscArgument::Float(f32::MAX)
    );
    assert_eq!(
        only(&event(&mapping, "fmin").fields[0]),
        OscArgument::Float(-f32::MAX)
    );
    assert!(mapping.skipped.is_empty());
}

#[test]
fn int_bounds_must_be_exact_32_bit_integers() {
    let mapping = mapped(&root(&[
        (
            "full",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":-2147483648,"MAX":2147483647},"VALUE":0"#,
        ),
        (
            "wide",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MAX":2147483648}"#,
        ),
        (
            "whole",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":1.0,"MAX":3}"#,
        ),
    ]));
    assert_eq!(
        parameter(&mapping, "full").fields[0].range,
        Some([f64::from(i32::MIN), f64::from(i32::MAX)])
    );
    // Not saturated to i32::MAX, and 1.0 is not read as the integer 1.
    assert_eq!(
        skipped(&mapping),
        [("/wide", "invalid_bounds"), ("/whole", "invalid_bounds")]
    );
}

#[test]
fn an_observed_value_rounds_once_and_stays_inside_the_rounded_range() {
    let mapping = mapped(&root(&[
        // 0.7 is no float: the minimum rounds up past 0.7f32, which VALUE 0.7 rounds to.
        (
            "edge",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0.7,"MAX":1},"VALUE":0.7"#,
        ),
        // Rounded once from the decimal text, not through a 64-bit float first.
        (
            "once",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"VALUE":0.1"#,
        ),
        ("over", r#""TYPE":"f","ACCESS":3,"VALUE":1e39"#),
        // Just above the midpoint between 1 and the next float: through a 64-bit float first
        // it lands on the midpoint and ties to 1; rounded once it goes up.
        (
            "tie",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0,"MAX":2},"VALUE":1.0000000596046447753906250000000001"#,
        ),
    ]));
    assert_eq!(
        parameter(&mapping, "tie").fields[0].default,
        OscArgument::Float(1.0f32.next_up())
    );
    let edge = &parameter(&mapping, "edge").fields[0];
    let low = edge.range.unwrap()[0];
    assert!(low > f64::from(0.7f32));
    assert_eq!(edge.default, OscArgument::Float(low as f32));
    assert_eq!(
        edge.source.as_ref().unwrap().seed_source,
        SeedSource::Observed
    );
    assert_eq!(
        parameter(&mapping, "once").fields[0].default,
        OscArgument::Float(0.1)
    );
    // No 32-bit float holds 1e39, so the VALUE is unusable and the form is an event
    // (decided 2026-12-08); its seed is replaced, not clamped to the float range.
    let over = &event(&mapping, "over").fields[0];
    assert_eq!(over.default, OscArgument::Float(0.0));
    assert_eq!(
        notices(&mapping),
        [
            // An event's unconstrained number takes no synthesized range.
            ("/over", "category_low_confidence"),
            ("/over", "value_seed_replaced"),
        ]
    );
    mapping.definition.validate().unwrap();
}

// ---- Validation across many generated forms ----

#[test]
fn every_mapped_definition_validates_across_generated_forms() {
    let types = [
        "f", "i", "s", "T", "F", "", "I", "N", "ff", "fis", "iT", "sss",
    ];
    let ranges = [
        "",
        r#","RANGE":{"MIN":0,"MAX":1}"#,
        r#","RANGE":{"MIN":-3.5}"#,
        r#","RANGE":{"MAX":0.1}"#,
        r#","RANGE":{"MIN":2,"MAX":2}"#,
        r#","RANGE":{"MIN":0.1,"MAX":0.30000001}"#,
        r#","RANGE":{"VALS":[3,1,2,3]}"#,
        r#","RANGE":{"VALS":["a","b","a"]}"#,
        r#","RANGE":{"VALS":[true,false]}"#,
        r#","RANGE":{"VALS":[0.25]}"#,
        r#","RANGE":{"MIN":-1e39,"MAX":1e39}"#,
        r#","RANGE":null"#,
        r#","RANGE":[null]"#,
        r#","RANGE":{"MIN":2147483647}"#,
        r#","RANGE":{"MAX":-2147483648}"#,
        r#","RANGE":{"MIN":3.4028234e38}"#,
        r#","RANGE":{"MAX":-3.4028234e38}"#,
    ];
    let values = [
        "",
        r#","VALUE":1"#,
        r#","VALUE":0.2"#,
        r#","VALUE":"a""#,
        r#","VALUE":true"#,
        r#","VALUE":{}"#,
        r#","VALUE":-7"#,
        r#","VALUE":null"#,
    ];
    let accesses = ["", r#","ACCESS":2"#, r#","ACCESS":3"#];
    let mut children = Vec::new();
    for (t, tag) in types.iter().enumerate() {
        for (r, range) in ranges.iter().enumerate() {
            for (v, value) in values.iter().enumerate() {
                for (a, access) in accesses.iter().enumerate() {
                    let name = format!("n{t}_{r}_{v}_{a}");
                    children.push((name, format!(r#""TYPE":"{tag}"{range}{value}{access}"#)));
                }
            }
        }
    }
    let borrowed: Vec<(&str, &str)> = children
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_str()))
        .collect();
    for overrides in [None, Some(Category::Event), Some(Category::Parameter)] {
        let overrides: Vec<CategoryOverride> = overrides
            .map(|category| {
                borrowed
                    .iter()
                    .map(|(name, body)| CategoryOverride {
                        full_path: format!("/{name}"),
                        form: body.split('"').nth(3).unwrap().to_owned(),
                        category,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mapping = with(&root(&borrowed), &overrides);
        mapping.definition.validate().unwrap();
        let entries = mapping.definition.events.len() + mapping.definition.parameters.len();
        assert_eq!(entries + mapping.skipped.len(), borrowed.len());
        assert!(entries > borrowed.len() / 10, "{entries} entries");
        let mut values = SurfaceValues::default();
        values.seed_all(&mapping.definition);
        for (entry, fields) in mapping.definition.entries() {
            for field in fields {
                let spec = field.spec();
                if let Some(current) = values.get(entry, &field.key).and_then(|v| v.number()) {
                    assert_eq!(spec.check(current), Ok(current), "{entry:?} {field:?}");
                }
            }
        }
    }
}

// ---- Keys and names ----

#[test]
fn only_an_addresss_later_entries_carry_the_form_in_their_keys() {
    let mapping = all_forms(&root(&[
        (
            "go",
            r#""TYPE":"","ACCESS":2,"OVERLOADS":[{"TYPE":"F","ACCESS":2},{"TYPE":"I"}]"#,
        ),
        ("go_bare", r#""TYPE":"i","ACCESS":2"#),
        ("Go-Bare", r#""TYPE":"i","ACCESS":2"#),
    ]));
    // `/go` makes three events: its own form keeps the bare key, then b (F's canonical B) and
    // i; the second plain slug `go_bare` collides.
    assert_eq!(
        keys(&mapping),
        ["go", "go_b", "go_i", "go_bare", "go_bare_2"]
    );
    let names: Vec<&str> = mapping
        .definition
        .events
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(names, ["go", "go (F)", "go (I)", "go_bare", "Go-Bare"]);
}

#[test]
fn the_root_can_be_an_entry_named_slash() {
    let mapping = mapped(r#"{"FULL_PATH":"/","TYPE":"f","ACCESS":3,"VALUE":0.5}"#);
    let root = &mapping.definition.parameters[0];
    assert_eq!((root.key.0.as_str(), root.name.as_str()), ("p_entry", "/"));
    assert_eq!(root.path, OscAddress::Absolute("/".into()));
}

#[test]
fn entries_whose_last_segments_repeat_take_parent_segments_until_their_names_read_apart() {
    // bopOS's `/0` as of 2026-12-08: three "gain"s and four "stop"s, which the face and the clip
    // editor showed alike. Each name takes as many trailing segments as it needs to be unique.
    let gain = r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"OVERLOADS":[{"TYPE":"ff"}]"#;
    let stop = r#""TYPE":"","ACCESS":2"#;
    let node = |path: &str, body: &str| format!(r#""FULL_PATH":"{path}",{body}"#);
    let container = |path: &str, children: &[(&str, String)]| {
        let members: Vec<String> = children
            .iter()
            .map(|(name, body)| format!(r#""{name}":{{{body}}}"#))
            .collect();
        format!(
            r#""FULL_PATH":"{path}","CONTENTS":{{{}}}"#,
            members.join(",")
        )
    };
    let seat = container(
        "/0",
        &[
            (
                "trig",
                container(
                    "/0/trig",
                    &[
                        ("gain", node("/0/trig/gain", gain)),
                        ("stop", node("/0/trig/stop", stop)),
                    ],
                ),
            ),
            (
                "tilt",
                container(
                    "/0/tilt",
                    &[
                        ("gain", node("/0/tilt/gain", gain)),
                        ("stop", node("/0/tilt/stop", stop)),
                    ],
                ),
            ),
            (
                "x",
                container(
                    "/0/x",
                    &[(
                        "y",
                        container("/0/x/y", &[("gain", node("/0/x/y/gain", gain))]),
                    )],
                ),
            ),
            (
                "z",
                container(
                    "/0/z",
                    &[(
                        "y",
                        container("/0/z/y", &[("gain", node("/0/z/y/gain", gain))]),
                    )],
                ),
            ),
            (
                "rate",
                node("/0/rate", r#""TYPE":"f","ACCESS":3,"VALUE":1.0"#),
            ),
        ],
    );
    let mapping = all_forms(&format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"0":{{{seat}}}}}}}"#
    ));
    fn names<'a>(mut entries: Vec<(&'a str, &'a str)>) -> Vec<(&'a str, &'a str)> {
        entries.sort();
        entries
    }
    assert_eq!(
        names(
            (mapping.definition.parameters.iter())
                .map(|p| (p.key.0.as_str(), p.name.as_str()))
                .collect()
        ),
        [
            ("0_rate", "rate"),
            ("0_tilt_gain", "tilt gain"),
            ("0_trig_gain", "trig gain"),
            ("0_x_y_gain", "x y gain"),
            ("0_z_y_gain", "z y gain"),
        ]
    );
    assert_eq!(
        names(
            (mapping.definition.events.iter())
                .map(|e| (e.key.0.as_str(), e.name.as_str()))
                .collect()
        ),
        [
            ("0_tilt_gain_ff", "tilt gain (ff)"),
            ("0_tilt_stop", "tilt stop"),
            ("0_trig_gain_ff", "trig gain (ff)"),
            ("0_trig_stop", "trig stop"),
            ("0_x_y_gain_ff", "x y gain (ff)"),
            ("0_z_y_gain_ff", "z y gain (ff)"),
        ]
    );
}

#[test]
fn an_overload_event_starts_from_its_parameters_value_where_it_can_hold_it() {
    // The live smoke test (2026-12-08): firing bopOS's `/bop/master [ff]` from its defaults sent
    // `0.0 0.0` and set the master to silence. The event's leading arguments that match the
    // parameter's types now start from the parameter's VALUE; the rest keep the neutral seed.
    let text = root(&[
        (
            "master",
            r#""TYPE":"f","ACCESS":3,"VALUE":0.95,"RANGE":{"MIN":0,"MAX":1},
               "OVERLOADS":[{"TYPE":"ff"},{"TYPE":"fs"},{"TYPE":"i"},{"TYPE":"sf"}]"#,
        ),
        // The event's own range leaves the parameter's 0.5 out.
        (
            "level",
            r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1},
               "OVERLOADS":[{"TYPE":"ff","RANGE":[{"MIN":0,"MAX":0.25},{"MIN":0,"MAX":1}]}]"#,
        ),
        // Only leading arguments: past the first that differs in type, nothing is taken.
        (
            "pair",
            r#""TYPE":"ff","ACCESS":3,"VALUE":[0.3,0.4],"OVERLOADS":[{"TYPE":"if"}]"#,
        ),
    ]);
    let mapping = all_forms(&text);
    let seeds = |key: &str| {
        (event(&mapping, key).fields.iter())
            .map(|f| (f.default.clone(), f.source.as_ref().unwrap().seed_source))
            .collect::<Vec<_>>()
    };
    let (observed, synthesized) = (SeedSource::Observed, SeedSource::Synthesized);
    let float = OscArgument::Float;
    assert_eq!(
        seeds("master_ff"),
        [(float(0.95), observed), (float(0.0), synthesized)]
    );
    assert_eq!(
        seeds("master_fs"),
        [
            (float(0.95), observed),
            (OscArgument::String(String::new()), synthesized)
        ]
    );
    // No leading argument of the parameter's type: nothing to take.
    assert_eq!(seeds("master_i"), [(OscArgument::Int(0), synthesized)]);
    assert_eq!(
        seeds("master_sf"),
        [
            (OscArgument::String(String::new()), synthesized),
            (float(0.0), synthesized)
        ]
    );
    assert_eq!(
        seeds("level_ff"),
        [(float(0.0), synthesized), (float(0.0), synthesized)]
    );
    assert_eq!(
        seeds("pair_if"),
        [
            (OscArgument::Int(0), synthesized),
            (float(0.0), synthesized)
        ]
    );
    // The parameter itself is unchanged.
    assert_eq!(parameter(&mapping, "master").fields[0].default, float(0.95));
}

#[test]
fn a_value_the_parameter_cannot_hold_is_no_usable_value_so_the_form_is_an_event() {
    // `ranges-and-seeds`' `/outside`: a VALUE of the right type outside the RANGE. As a
    // parameter it started from zero brought into the range, which Play then sent; it has
    // nothing of the receiver's to hold, as a form with no VALUE hasn't.
    let text = root(&[
        (
            "outside",
            r#""TYPE":"f","ACCESS":3,"VALUE":1.5,"RANGE":{"MIN":0,"MAX":1}"#,
        ),
        (
            "written",
            r#""TYPE":"f","ACCESS":2,"VALUE":1.5,"RANGE":{"MIN":0,"MAX":1}"#,
        ),
        (
            "choice",
            r#""TYPE":"s","ACCESS":3,"VALUE":"z","RANGE":{"VALS":["a","b"]}"#,
        ),
        (
            "inside",
            r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}"#,
        ),
    ]);
    let mapping = mapped(&text);
    assert_eq!(keys(&mapping), ["inside", "outside", "written", "choice"]);
    assert_eq!(
        parameter(&mapping, "inside").fields[0]
            .source
            .as_ref()
            .unwrap()
            .seed_source,
        SeedSource::Observed
    );
    let mut found = notices(&mapping);
    found.sort();
    assert_eq!(
        found,
        [
            ("/choice", "category_low_confidence"),
            ("/choice", "value_seed_replaced"),
            ("/outside", "category_low_confidence"),
            ("/outside", "value_seed_replaced"),
            ("/written", "value_seed_replaced"),
        ]
    );
    // The user can still choose a parameter: it then starts from the neutral seed, as before.
    let chosen = with(&text, &[choose("/outside", "f", Category::Parameter)]);
    let outside = parameter(&chosen, "outside");
    assert_eq!(outside.fields[0].default, OscArgument::Float(0.0));
}

// ---- Categories and overloads ----

fn choose(path: &str, form: &str, category: Category) -> CategoryOverride {
    CategoryOverride {
        full_path: path.into(),
        form: form.into(),
        category,
    }
}

#[test]
fn a_primary_chosen_as_an_event_hands_the_parameter_to_an_overload_only_if_one_is_chosen() {
    let text = root(&[(
        "x",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"OVERLOADS":[{"TYPE":"i","VALUE":2,"RANGE":{"MIN":0,"MAX":5}},{"TYPE":"ff","VALUE":[0,1]}]"#,
    )]);
    // Overloads import only when asked for (decided 2026-12-09): the primary alone, an event.
    let mapping = with(&text, &[choose("/x", "f", Category::Event)]);
    assert_eq!(keys(&mapping), ["x"]);
    assert_eq!(
        event(&mapping, "x").source.as_ref().unwrap().category,
        CategorySource::User
    );
    assert_eq!(notices(&mapping), []);
    assert_eq!(
        statuses(&mapping, "/x"),
        [
            FormStatus::Imported,
            FormStatus::Offered,
            FormStatus::Offered
        ]
    );
    // Choosing the `i` overload as the parameter imports it; `ff` stays offered.
    let mapping = with(
        &text,
        &[
            choose("/x", "f", Category::Event),
            choose("/x", "i", Category::Parameter),
        ],
    );
    assert_eq!(keys(&mapping), ["x_i", "x"]);
    assert_eq!(notices(&mapping), [("/x", "parameter_overload_selected")]);
    assert_eq!(mapping.notices[0].detail, "TYPE i");
    assert_eq!(
        statuses(&mapping, "/x"),
        [
            FormStatus::Imported,
            FormStatus::Imported,
            FormStatus::Offered
        ]
    );
}

// Overloads off by default (decided 2026-12-09): a node imports its own form; an overload imports
// when ticked, as an event; a node with no usable form of its own takes its first usable overload.

#[test]
fn a_node_imports_its_own_form_and_offers_its_overloads() {
    let text = root(&[(
        "gain",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1},"DESCRIPTION":"Gain",
           "OVERLOADS":[{"TYPE":"ff","ACCESS":2,"DESCRIPTION":"Fade"},{"TYPE":"s","ACCESS":2,"RANGE":{"VALS":["stop"]}},{"TYPE":"d"}]"#,
    )]);
    let mapping = mapped(&text);
    assert_eq!(keys(&mapping), ["gain"]);
    assert_eq!(skipped(&mapping), []);
    assert_eq!(notices(&mapping), []);
    let listed: Vec<(Option<&str>, &str, bool, FormStatus)> = (mapping.forms[0].forms.iter())
        .map(|f| {
            let source_type = f.source_type.as_deref();
            (source_type, f.description.as_str(), f.overload, f.status)
        })
        .collect();
    assert_eq!(
        listed,
        [
            (Some("f"), "Gain", false, FormStatus::Imported),
            (Some("ff"), "Fade", true, FormStatus::Offered),
            // An overload without a DESCRIPTION shows its owner's.
            (Some("s"), "Gain", true, FormStatus::Offered),
            (
                Some("d"),
                "Gain",
                true,
                FormStatus::Unusable(SkipReason::UnsupportedType)
            ),
        ]
    );
    // An address without OVERLOADS lists no forms.
    assert!(
        mapped(&root(&[("go", r#""TYPE":"","ACCESS":2"#)]))
            .forms
            .is_empty()
    );
}

#[test]
fn a_ticked_overload_imports_as_an_event_unless_the_user_chose_otherwise() {
    let text = root(&[(
        "gain",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1},
           "OVERLOADS":[{"TYPE":"ff","ACCESS":2},{"TYPE":"i","ACCESS":3,"VALUE":1,"RANGE":{"MIN":0,"MAX":2}},{"TYPE":"d"}]"#,
    )]);
    let ticked =
        |forms: &[FormChoice]| map(&tree(&text), Some(&info("{}")), &endpoint(), &[], forms);
    // `i` reports a VALUE, which would make it a parameter by inference: ticked, it is an event.
    let mapping = ticked(&[tick("/gain", "i"), tick("/gain", "ff")]);
    assert_eq!(keys(&mapping), ["gain", "gain_ff", "gain_i"]);
    let i = event(&mapping, "gain_i").source.as_ref().unwrap();
    assert_eq!(i.category, CategorySource::User);
    assert_eq!(notices(&mapping), []);
    assert_eq!(
        statuses(&mapping, "/gain"),
        [
            FormStatus::Imported,
            FormStatus::Imported,
            FormStatus::Imported,
            FormStatus::Unusable(SkipReason::UnsupportedType),
        ]
    );
    // A ticked form that can't import is reported, as an unticked one isn't.
    let mapping = ticked(&[tick("/gain", "d")]);
    assert_eq!(keys(&mapping), ["gain"]);
    assert_eq!(skipped(&mapping), [("/gain", "unsupported_type")]);
    // The user's category choice wins over the tick.
    let mapping = map(
        &tree(&text),
        None,
        &endpoint(),
        &[
            choose("/gain", "f", Category::Event),
            choose("/gain", "i", Category::Parameter),
        ],
        &[tick("/gain", "i")],
    );
    assert_eq!(keys(&mapping), ["gain_i", "gain"]);
    assert_eq!(
        parameter(&mapping, "gain_i").fields[0].value_type,
        FieldType::Int
    );
}

#[test]
fn a_node_with_no_usable_form_of_its_own_imports_its_first_usable_overload() {
    let mapping = mapped(&root(&[
        // No TYPE of its own: the first overload stands in.
        (
            "untyped",
            r#""ACCESS":2,"OVERLOADS":[{"TYPE":"ff"},{"TYPE":"i"}]"#,
        ),
        // An unsupported own form, then an unusable overload: the first usable one stands in,
        // weighed as the node's own form would be (a parameter, from its VALUE).
        (
            "wide",
            r#""TYPE":"d","ACCESS":3,"OVERLOADS":[{"TYPE":"h"},{"TYPE":"f","VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}},{"TYPE":"i","VALUE":1}]"#,
        ),
        // A container with CONTENTS and OVERLOADS but no TYPE.
        (
            "box",
            r#""OVERLOADS":[{"TYPE":"","ACCESS":2}],"CONTENTS":{"in":{"FULL_PATH":"/box/in","TYPE":"i","ACCESS":2}}"#,
        ),
    ]));
    assert_eq!(keys(&mapping), ["wide", "untyped", "box", "box_in"]);
    assert_eq!(
        event(&mapping, "untyped")
            .source
            .as_ref()
            .unwrap()
            .source_type,
        "ff"
    );
    assert_eq!(
        parameter(&mapping, "wide")
            .source
            .as_ref()
            .unwrap()
            .source_type,
        "f"
    );
    // The forms tried before the stand-in say why they were passed over; later ones are offered.
    assert_eq!(
        skipped(&mapping),
        [
            ("/untyped", "missing_type"),
            ("/wide", "unsupported_type"),
            ("/wide", "unsupported_type"),
        ]
    );
    assert_eq!(
        statuses(&mapping, "/wide"),
        [
            FormStatus::Unusable(SkipReason::UnsupportedType),
            FormStatus::Unusable(SkipReason::UnsupportedType),
            FormStatus::Imported,
            FormStatus::Offered,
        ]
    );
    assert!(notices(&mapping).contains(&("/wide", "parameter_overload_selected")));
}

#[test]
fn a_tick_that_names_no_form_is_reported_once_and_one_on_the_own_form_changes_nothing() {
    let text = root(&[(
        "x",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"OVERLOADS":[{"TYPE":"fs","ACCESS":2}]"#,
    )]);
    let ticked =
        |forms: &[FormChoice]| map(&tree(&text), Some(&info("{}")), &endpoint(), &[], forms);
    let mapping = ticked(&[tick("/x", "ii"), tick("/x", "ii"), tick("/y", "f")]);
    assert_eq!(keys(&mapping), ["x"]);
    let unmatched: Vec<_> = (mapping.notices.iter())
        .filter(|n| n.code == NoticeCode::FormUnmatched)
        .map(|n| (n.path.as_str(), n.detail.as_str()))
        .collect();
    assert_eq!(
        unmatched,
        [
            ("/x", "no form with TYPE ii at this address"),
            ("/y", "no form with TYPE f at this address"),
        ]
    );
    assert_eq!(ticked(&[tick("/x", "f")]), mapped(&text));
}

#[test]
fn the_users_parameter_wins_and_a_second_choice_is_refused() {
    let text = root(&[(
        "x",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"OVERLOADS":[{"TYPE":"i","VALUE":2,"RANGE":{"MIN":0,"MAX":5}},{"TYPE":"s","ACCESS":2,"RANGE":{"VALS":["a"]}}]"#,
    )]);
    let mapping = with(
        &text,
        &[
            choose("/x", "i", Category::Parameter),
            choose("/x", "s", Category::Parameter),
        ],
    );
    assert_eq!(keys(&mapping), ["x"]);
    assert_eq!(
        parameter(&mapping, "x").fields[0].value_type,
        FieldType::Int
    );
    assert_eq!(skipped(&mapping), [("/x", "parameter_conflict")]);
    assert_eq!(
        notices(&mapping),
        [
            ("/x", "parameter_overload_selected"),
            ("/x", "alternate_value_form_retained")
        ]
    );
    // The primary is kept as an alternative; the second choice is refused.
    assert_eq!(
        statuses(&mapping, "/x"),
        [
            FormStatus::Alternate,
            FormStatus::Imported,
            FormStatus::Unusable(SkipReason::ParameterConflict),
        ]
    );
}

#[test]
fn malformed_values_and_hints_are_replaced_or_ignored_with_a_notice() {
    let mapping = mapped(&root(&[
        // Not exact 32-bit integers.
        (
            "half",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":0,"MAX":9},"VALUE":2.5"#,
        ),
        (
            "huge",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":0,"MAX":9},"VALUE":1e10"#,
        ),
        // One value for two arguments is no shorthand; two for one is too many.
        (
            "pair",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"VALUE":[0.5,0.5]"#,
        ),
        // Hints of the wrong length or kind are ignored, not fatal.
        (
            "unit",
            r#""TYPE":"ff","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"VALUE":0,"UNIT":["m"]"#,
        ),
        (
            "kind",
            r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"VALUE":0,"CLIPMODE":[3]"#,
        ),
    ]));
    // An unusable VALUE leaves no value to hold: each is an event (decided 2026-12-08).
    for key in ["half", "huge"] {
        assert_eq!(
            event(&mapping, key).fields[0].default,
            OscArgument::Int(0),
            "{key}"
        );
    }
    assert_eq!(
        event(&mapping, "pair").fields[0].default,
        OscArgument::Float(0.0)
    );
    assert_eq!(
        parameter(&mapping, "unit").fields[0]
            .source
            .as_ref()
            .unwrap()
            .unit,
        None
    );
    assert_eq!(
        parameter(&mapping, "kind").fields[0]
            .source
            .as_ref()
            .unwrap()
            .clipmode,
        None
    );
    assert_eq!(
        notices(&mapping),
        [
            // An unusable VALUE is no evidence of a held value either.
            ("/half", "category_low_confidence"),
            ("/half", "value_seed_replaced"),
            ("/huge", "category_low_confidence"),
            ("/huge", "value_seed_replaced"),
            ("/pair", "category_low_confidence"),
            ("/pair", "value_seed_replaced"),
            ("/unit", "attribute_shape"),
            ("/kind", "attribute_shape"),
        ]
    );
}

#[test]
fn vals_stop_at_the_first_distinct_value_past_the_limit() {
    // 65 distinct values, then one of the wrong kind: the limit is met first and nothing after
    // it is read. Duplicates don't count towards it.
    let ints: Vec<String> = (0..65).map(|v| v.to_string()).collect();
    let words: Vec<String> = (0..65).map(|v| format!(r#""w{v}""#)).collect();
    let sixty_four: Vec<String> = (0..64).chain(0..64).map(|v| v.to_string()).collect();
    let mapping = mapped(&root(&[
        (
            "ints",
            &format!(
                r#""TYPE":"i","ACCESS":2,"RANGE":{{"VALS":[{},"x"]}}"#,
                ints.join(",")
            ),
        ),
        (
            "words",
            &format!(
                r#""TYPE":"s","ACCESS":2,"RANGE":{{"VALS":[{},1]}}"#,
                words.join(",")
            ),
        ),
        (
            "full",
            &format!(
                r#""TYPE":"i","ACCESS":2,"RANGE":{{"VALS":[{}]}}"#,
                sixty_four.join(",")
            ),
        ),
    ]));
    assert_eq!(
        skipped(&mapping),
        [("/ints", "enum_limit"), ("/words", "enum_limit")]
    );
    assert_eq!(event(&mapping, "full").fields[0].options.len(), 64);
}

#[test]
fn float_option_labels_are_short_and_zero_is_unsigned() {
    let mapping = mapped(&root(&[(
        "v",
        r#""TYPE":"f","ACCESS":2,"RANGE":{"VALS":[1e30,-0.0,0.25,1e-7,-2.5e20,123456.5]}"#,
    )]));
    let labels: Vec<&str> = event(&mapping, "v").fields[0]
        .options
        .iter()
        .map(|o| o.label.as_str())
        .collect();
    assert_eq!(labels, ["1e30", "0", "0.25", "1e-7", "-2.5e20", "123456.5"]);
}

#[test]
fn an_unusable_form_does_not_block_a_usable_one_with_the_same_type() {
    let mapping = mapped(&root(&[(
        "x",
        r#""TYPE":"f","ACCESS":1,"OVERLOADS":[{"TYPE":"f","ACCESS":2},{"TYPE":"f","ACCESS":2}]"#,
    )]));
    // The read-only primary is reported; the first usable `f` stands in for it; a second usable
    // `f` is a duplicate form, which only the forms list says, since nobody ticked it.
    assert_eq!(skipped(&mapping), [("/x", "read_only")]);
    assert_eq!(keys(&mapping), ["x"]);
    assert_eq!(
        event(&mapping, "x").source.as_ref().unwrap().source_type,
        "f"
    );
    assert_eq!(
        statuses(&mapping, "/x"),
        [
            FormStatus::Unusable(SkipReason::ReadOnly),
            FormStatus::Imported,
            FormStatus::Unusable(SkipReason::DuplicateForm),
        ]
    );
}

/// Decided 2026-12-08: a form with no usable VALUE is an event, whatever its ACCESS. qtable's
/// parameter is a value it holds and Play sends again; a receiver that reports none gives it
/// nothing to hold, and a seed made up from the range (a minimum: `/pvs/preset/recall 1`
/// recalls a preset, `/all/point/gain0 0.0` silences a gain) would be sent as if it were one.
#[test]
fn a_form_with_no_usable_value_is_an_event_so_no_parameter_holds_a_made_up_value() {
    let mapping = mapped(&root(&[
        // The sampler's preset recall and bopOS's point gains, as fetched on 2026-12-08.
        (
            "recall",
            r#""TYPE":"i","ACCESS":3,"RANGE":{"MIN":1,"MAX":64}"#,
        ),
        ("gain0", r#""TYPE":"f","RANGE":{"MIN":0,"MAX":1}"#),
        (
            "empty",
            r#""TYPE":"f","ACCESS":3,"VALUE":{},"RANGE":{"MIN":0,"MAX":1}"#,
        ),
        ("half", r#""TYPE":"ff","ACCESS":3,"VALUE":[0.5,null]"#),
        (
            "level",
            r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}"#,
        ),
        // A T or F tag is itself the value.
        ("on", r#""TYPE":"T","ACCESS":3"#),
    ]));
    let parameters: Vec<_> = mapping
        .definition
        .parameters
        .iter()
        .map(|p| p.key.0.as_str())
        .collect();
    assert_eq!(parameters, ["level", "on"]);
    let events: Vec<_> = mapping
        .definition
        .events
        .iter()
        .map(|e| e.key.0.as_str())
        .collect();
    assert_eq!(events, ["recall", "gain0", "empty", "half"]);
    // Each is a guess the user can override, as an inferred parameter was.
    assert_eq!(
        notices(&mapping)
            .into_iter()
            .filter(|(_, code)| *code == "category_low_confidence")
            .map(|(path, _)| path)
            .collect::<Vec<_>>(),
        ["/recall", "/gain0", "/empty", "/half"]
    );
    // So every numeric parameter starts from what the receiver reported.
    let level = &parameter(&mapping, "level").fields[0];
    assert_eq!(
        level.source.as_ref().unwrap().seed_source,
        SeedSource::Observed
    );
    assert_eq!(level.default, OscArgument::Float(0.5));
}

#[test]
fn a_users_choice_drops_the_inference_notices() {
    let text = root(&[
        ("guess", r#""TYPE":"f","RANGE":{"MIN":0,"MAX":1}"#),
        (
            "w",
            r#""TYPE":"f","ACCESS":2,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}"#,
        ),
    ]);
    assert_eq!(
        notices(&mapped(&text)),
        [
            ("/guess", "category_low_confidence"),
            ("/w", "write_only_value")
        ]
    );
    let chosen = with(
        &text,
        &[
            choose("/guess", "f", Category::Parameter),
            choose("/w", "f", Category::Parameter),
        ],
    );
    assert_eq!(notices(&chosen), []);
}

#[test]
fn a_trigger_cannot_be_chosen_as_a_parameter_and_t_matches_f() {
    let text = root(&[
        ("go", r#""TYPE":"N","ACCESS":2"#),
        ("on", r#""TYPE":"T","ACCESS":2"#),
    ]);
    let mapping = with(
        &text,
        &[
            choose("/go", "N", Category::Parameter),
            choose("/on", "F", Category::Parameter),
        ],
    );
    assert_eq!(skipped(&mapping), [("/go", "trigger_cannot_be_parameter")]);
    assert_eq!(keys(&mapping), ["on"]);
}

#[test]
fn a_write_only_form_with_a_value_is_a_parameter_with_a_notice() {
    let mapping = mapped(&root(&[(
        "w",
        r#""TYPE":"f","ACCESS":2,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}"#,
    )]));
    assert_eq!(keys(&mapping), ["w"]);
    assert_eq!(mapping.definition.parameters.len(), 1);
    assert_eq!(notices(&mapping), [("/w", "write_only_value")]);
}

#[test]
fn an_overload_takes_its_owners_access_and_critical_and_description() {
    let mapping = all_forms(&root(&[
        (
            "r",
            r#""TYPE":"f","ACCESS":1,"OVERLOADS":[{"TYPE":"i"},{"TYPE":"s","ACCESS":2}]"#,
        ),
        (
            "c",
            r#""TYPE":"","ACCESS":2,"CRITICAL":true,"DESCRIPTION":"Go","OVERLOADS":[{"TYPE":"i","CRITICAL":false}]"#,
        ),
    ]));
    assert_eq!(
        skipped(&mapping),
        [("/r", "read_only"), ("/r", "read_only")]
    );
    assert_eq!(keys(&mapping), ["r", "c", "c_i"]);
    assert_eq!(event(&mapping, "c_i").description, "Go");
    assert_eq!(
        notices(&mapping),
        [("/c", "critical_transport"), ("/c", "critical_transport")]
    );
}

// ---- Tree shape ----

#[test]
fn malformed_paths_and_overloads_are_reported_and_their_siblings_kept() {
    let text = r#"{"FULL_PATH":"/","CONTENTS":{
        "a":{"FULL_PATH":"/a","CONTENTS":{"b":{"FULL_PATH":"/a/b","TYPE":"i","ACCESS":2}}},
        "a/b":{"FULL_PATH":"/a/b","TYPE":"f","ACCESS":2},
        "nopath":{"TYPE":"i","ACCESS":2},
        "space":{"FULL_PATH":"/sp ace","TYPE":"i","ACCESS":2},
        "box":{"FULL_PATH":"/elsewhere","CONTENTS":{
            "k":{"FULL_PATH":"/elsewhere/k","TYPE":"i","ACCESS":2},
            "j":{"FULL_PATH":"/box/j","TYPE":"i","ACCESS":2}}},
        "odd":{"FULL_PATH":"/odd","TYPE":5},
        "nest":{"FULL_PATH":"/nest","TYPE":"i","ACCESS":2,"OVERLOADS":[{"TYPE":"f","OVERLOADS":[]}]},
        "ok":{"FULL_PATH":"/ok","TYPE":"i","ACCESS":2}}}"#;
    // A malformed overload is reported when ticked; unticked, the forms list says why.
    let mapping = all_forms(text);
    assert_eq!(
        skipped(&mapping),
        [
            ("/a/b", "duplicate_path"),
            ("/nopath", "missing_full_path"),
            ("/sp ace", "invalid_path"),
            ("/elsewhere", "path_mismatch"),
            ("/elsewhere/k", "path_mismatch"),
            ("/odd", "invalid_type"),
            ("/nest", "nested_overloads"),
        ]
    );
    // Below a container with a wrong path, the CONTENTS names still give each child's address:
    // a child that agrees with them is kept, one that follows the container's word is reported.
    assert_eq!(keys(&mapping), ["a_b", "box_j", "nest", "ok"]);
    mapping.definition.validate().unwrap();
}

// ---- The Output ----

#[test]
fn no_host_info_leaves_the_destination_unresolved() {
    let mapping = map(
        &tree(&root(&[(
            "g",
            r#""TYPE":"f","ACCESS":3,"VALUE":0,"RANGE":{"MIN":0,"MAX":1}"#,
        )])),
        None,
        &endpoint(),
        &[],
        &[],
    );
    assert_eq!(mapping.output, None);
    assert_eq!(notices(&mapping), [("/", "host_info_unavailable")]);
    assert_eq!(mapping.definition.name, "receiver.local:9000");
    assert_eq!(keys(&mapping), ["g"]);
}

#[test]
fn a_destination_is_used_as_advertised_or_refused() {
    let output = |host_info: &str| {
        let ipv4 = Endpoint::new("10.0.0.5", 8080);
        let mapping = map(
            &tree(r#"{"FULL_PATH":"/"}"#),
            Some(&info(host_info)),
            &ipv4,
            &[],
            &[],
        );
        let codes = notices(&mapping)
            .into_iter()
            .map(|(_, code)| code.to_owned())
            .collect::<Vec<_>>();
        (mapping.output, codes)
    };
    let (proposed, codes) = output("{}");
    let proposed = proposed.unwrap();
    assert_eq!(proposed.name, "10.0.0.5:8080");
    assert_eq!(
        (
            proposed.destination.host.as_str(),
            proposed.destination.port
        ),
        ("10.0.0.5", 8080)
    );
    assert!(codes.is_empty());
    // A NAME is trimmed to its first non-blank line and to 64 characters.
    let (proposed, _) = output(r#"{"NAME":"\n  My Synth \nmodel 7"}"#);
    assert_eq!(proposed.unwrap().name, "My Synth");
    let long = "é".repeat(70);
    let (proposed, _) = output(&format!(r#"{{"NAME":"{long}"}}"#));
    assert_eq!(proposed.unwrap().name, "é".repeat(64));
    let (proposed, _) = output(&format!(r#"{{"NAME":"{} x"}}"#, "a".repeat(63)));
    assert_eq!(proposed.unwrap().name, "a".repeat(63));
    // A blank NAME is no name.
    let (proposed, _) = output(r#"{"NAME":"  ","OSC_TRANSPORT":"udp","OSC_PORT":1}"#);
    let proposed = proposed.unwrap();
    assert_eq!(proposed.destination.port, 1);
    assert_eq!(proposed.name, "10.0.0.5:8080");
    for refused in [
        r#"{"OSC_IP":"::"}"#,
        r#"{"OSC_IP":""}"#,
        r#"{"OSC_IP":"[::]"}"#,
        r#"{"OSC_IP":"::ffff:0.0.0.0"}"#,
        r#"{"OSC_IP":"0.0.0.0"}"#,
        r#"{"OSC_IP":"fe80::1"}"#,
        r#"{"OSC_IP":"10.0.0.5:9000"}"#,
        r#"{"OSC_IP":"http://10.0.0.5"}"#,
        r#"{"OSC_IP":"10.0.0.5/x"}"#,
        r#"{"OSC_IP":"has space"}"#,
        r#"{"OSC_IP":5}"#,
        r#"{"OSC_PORT":0}"#,
        r#"{"OSC_PORT":65537}"#,
        r#"{"OSC_PORT":"9000"}"#,
        r#"{"OSC_TRANSPORT":"SCTP"}"#,
    ] {
        assert_eq!(
            output(refused),
            (None, vec!["invalid_destination".to_owned()]),
            "{refused}"
        );
    }
    assert_eq!(
        output(r#"{"OSC_TRANSPORT":"TCP","OSC_PORT":0}"#),
        (None, vec!["tcp_unsupported".to_owned()])
    );
}

#[test]
fn an_address_qtable_cannot_send_to_is_refused_with_its_reason() {
    let detail = |endpoint: &Endpoint, host_info: &str| {
        let mapping = map(
            &tree(r#"{"FULL_PATH":"/"}"#),
            Some(&info(host_info)),
            endpoint,
            &[],
            &[],
        );
        assert_eq!(mapping.output, None, "{host_info}");
        let [notice] = mapping.notices.as_slice() else {
            panic!("{host_info}: {:?}", mapping.notices)
        };
        assert_eq!(notice.code, NoticeCode::InvalidDestination);
        (notice.detail.clone(), mapping.definition.name)
    };
    // An IPv6 literal, advertised or the HTTP host's: the sender socket is IPv4.
    let (why, name) = detail(&endpoint(), r#"{"OSC_IP":"fe80::1"}"#);
    assert!(why.contains("IPv6") && why.contains("OSC_IP"), "{why}");
    assert_eq!(name, "receiver.local:9000");
    let (why, name) = detail(&Endpoint::new("::1", 80), "{}");
    assert!(
        why.contains("IPv6") && why.contains("the HTTP host"),
        "{why}"
    );
    assert_eq!(name, "[::1]:80", "the label still brackets it");
    // A string that only resembles a host.
    let (why, _) = detail(&endpoint(), r#"{"OSC_IP":"10.0.0.5:9000"}"#);
    assert!(why.contains("not a host name"), "{why}");
    // The brackets of an IPv4-mapped form don't hide an unspecified address.
    let (why, _) = detail(&endpoint(), r#"{"OSC_IP":"[::]"}"#);
    assert!(why.contains("IPv6"), "{why}");
    // A name and an IPv4 address are fine, and surrounding space goes.
    for (host, expected) in [("synth.local", "synth.local"), (" 10.1.2.3 ", "10.1.2.3")] {
        let mapping = map(
            &tree(r#"{"FULL_PATH":"/"}"#),
            Some(&info(&format!(r#"{{"OSC_IP":"{host}"}}"#))),
            &endpoint(),
            &[],
            &[],
        );
        assert_eq!(mapping.output.unwrap().destination.host, expected);
    }
}

#[test]
fn an_endpoint_from_a_url_keeps_the_host_as_written_without_brackets_and_the_path() {
    use crate::oscquery::HttpUrl;
    let url = |text: &str| Endpoint::from_url(&HttpUrl::parse(text).unwrap());
    assert_eq!(
        url("http://[::1]:8080/foo/bar"),
        Endpoint {
            host: "::1".into(),
            port: 8080,
            path: "/foo/bar".into(),
        }
    );
    assert_eq!(
        url("http://localhost"),
        Endpoint {
            host: "localhost".into(),
            port: 80,
            path: "/".into(),
        }
    );
}

#[test]
fn a_subtree_whose_root_has_no_full_path_is_placed_by_the_path_it_was_requested_at() {
    // What `http://host/foo/bar` may return: the subtree, its root bare, its methods absolute.
    let text = r#"{"CONTENTS":{"gain":{"FULL_PATH":"/foo/bar/gain","TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}}}}"#;
    let at = |path: &str| {
        let mut endpoint = endpoint();
        endpoint.path = path.into();
        map(&tree(text), None, &endpoint, &[], &[])
    };
    let mapping = at("/foo/bar");
    assert_eq!(keys(&mapping), ["foo_bar_gain"]);
    assert!(mapping.skipped.is_empty(), "{:?}", mapping.skipped);
    // Asked for the whole tree, the same reply disagrees with itself, which is reported.
    let mapping = at("/");
    assert!(keys(&mapping).is_empty());
    assert_eq!(
        mapping
            .skipped
            .iter()
            .map(|s| (s.path.as_str(), s.reason.code()))
            .collect::<Vec<_>>(),
        [("/foo/bar/gain", "path_mismatch")]
    );
    // A path that is no address is no mount.
    assert_eq!(at("not a path").skipped.len(), 1);
    // The root's own FULL_PATH wins over the request path.
    let own = r#"{"FULL_PATH":"/other","CONTENTS":{"g":{"FULL_PATH":"/other/g","TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}}}}"#;
    let mut endpoint = endpoint();
    endpoint.path = "/foo/bar".into();
    assert_eq!(
        keys(&map(&tree(own), None, &endpoint, &[], &[])),
        ["other_g"]
    );
}

#[test]
fn a_template_keys_its_entries_by_the_path_under_its_mount() {
    let text = r#"{"FULL_PATH":"/","CONTENTS":{"strings":{"FULL_PATH":"/strings","CONTENTS":{
        "p":{"FULL_PATH":"/strings/p","CONTENTS":{"gain":{"FULL_PATH":"/strings/p/gain","TYPE":"f","ACCESS":3,"VALUE":0.5,"RANGE":{"MIN":0,"MAX":1}}}},
        "e":{"FULL_PATH":"/strings/e","CONTENTS":{"note":{"FULL_PATH":"/strings/e/note","TYPE":"ii","ACCESS":2}}}}},
      "strings2":{"FULL_PATH":"/strings2","CONTENTS":{"x":{"FULL_PATH":"/strings2/x","TYPE":"f","ACCESS":2}}},
      "strings_extra":{"FULL_PATH":"/strings_extra","TYPE":"i","ACCESS":2}}}"#;
    let mapping = map_template(&tree(text), None, &endpoint(), &[], &[], "/strings");
    // Under the mount, the key is the rest; outside it (`/strings2`), the whole path.
    assert_eq!(
        keys(&mapping),
        ["p_gain", "e_note", "strings2_x", "strings_extra"]
    );
    // The addresses stay absolute, whole.
    assert_eq!(
        mapping.definition.parameters[0].path,
        OscAddress::Absolute("/strings/p/gain".into())
    );
    // Without a mount the keys carry the target.
    let mapping = map(&tree(text), None, &endpoint(), &[], &[]);
    assert_eq!(
        keys(&mapping),
        [
            "strings_p_gain",
            "strings_e_note",
            "strings2_x",
            "strings_extra"
        ]
    );
}

#[test]
fn an_override_that_names_no_form_is_reported_once() {
    let text = root(&[(
        "a",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"OVERLOADS":[{"TYPE":"fs","ACCESS":2}]"#,
    )]);
    let choose = |full_path: &str, form: &str| CategoryOverride {
        full_path: full_path.into(),
        form: form.into(),
        category: Category::Event,
    };
    let mapping = with(
        &text,
        &[
            choose("/a", "f"),
            choose("/a", "fs"),
            choose("/a", "i"),
            choose("/a", "i"),
            choose("/nowhere", "f"),
            // T and F match each other, so a missing B is the same missing form.
            choose("/a", "T"),
        ],
    );
    let unmatched: Vec<_> = mapping
        .notices
        .iter()
        .filter(|n| n.code == NoticeCode::OverrideUnmatched)
        .map(|n| (n.path.as_str(), n.form.as_deref()))
        .collect();
    assert_eq!(
        unmatched,
        [
            ("/a", Some("i")),
            ("/nowhere", Some("f")),
            ("/a", Some("B"))
        ]
    );
    // An override that matches a form that is skipped isn't unmatched: the skip says why.
    let read_only = root(&[("r", r#""TYPE":"f","ACCESS":1"#)]);
    let mapping = with(&read_only, &[choose("/r", "f")]);
    assert!(
        mapping
            .notices
            .iter()
            .all(|n| n.code != NoticeCode::OverrideUnmatched)
    );
    assert_eq!(mapping.skipped.len(), 1);
}

#[test]
fn a_notice_about_one_of_several_forms_names_the_form() {
    let text = root(&[(
        "x",
        r#""TYPE":"f","ACCESS":3,"RANGE":{"MIN":0,"MAX":1},"CRITICAL":true,"OVERLOADS":[{"TYPE":"fs","ACCESS":2,"RANGE":[{"MIN":0,"MAX":1},{"VALS":["a"]}]}]"#,
    )]);
    let mapping = all_forms(&text);
    let about: Vec<_> = mapping
        .notices
        .iter()
        .filter(|n| n.path == "/x")
        .map(|n| (n.code.code(), n.form.as_deref()))
        .collect();
    // The CRITICAL owner's flag lands on both of its forms, each in its own notice.
    assert!(
        about.contains(&("critical_transport", Some("f"))),
        "{about:?}"
    );
    assert!(
        about.contains(&("critical_transport", Some("fs"))),
        "{about:?}"
    );
    assert!(
        about.contains(&("category_low_confidence", Some("f"))),
        "{about:?}"
    );
}

#[test]
fn unadvertised_attributes_are_named_once_and_read_all_the_same() {
    let text = root(&[(
        "x",
        r#""TYPE":"f","ACCESS":3,"VALUE":0.5,"UNIT":"distance.m","OVERLOADS":[{"TYPE":"i"}]"#,
    )]);
    let mapping = map(
        &tree(&text),
        Some(&info(r#"{"EXTENSIONS":{"ACCESS":true,"VALUE":false}}"#)),
        &endpoint(),
        &[],
        &[],
    );
    let notice = mapping
        .notices
        .iter()
        .find(|n| n.code == NoticeCode::ExtensionsNotAdvertised)
        .unwrap();
    assert_eq!(
        (notice.path.as_str(), notice.detail.as_str()),
        ("/", "VALUE, UNIT, OVERLOADS")
    );
    // The `i` overload, unticked, makes no entry, so the parameter's key is its path alone.
    let unit = &parameter(&mapping, "x").fields[0]
        .source
        .as_ref()
        .unwrap()
        .unit;
    assert_eq!(unit.as_deref(), Some("distance.m"));
}

// ---- Argument names ----
//
// ARGUMENT_NAMES, as drafted for the OSCQuery proposal on 2026-12-09: one string per type tag,
// `null` for an unnamed one, on a method and on each overload, nothing inherited.

fn argument_names(fields: &[FieldDef]) -> Vec<&str> {
    fields.iter().map(|f| f.name.as_str()).collect()
}

#[test]
fn argument_names_name_each_argument_and_an_unnamed_one_keeps_qtables_name() {
    let mapping = mapped(&root(&[
        (
            "play",
            r#""TYPE":"sfffi","ACCESS":2,"ARGUMENT_NAMES":["folder","density","gain","fade","play2end"]"#,
        ),
        // `null`, and text with nothing in it, name nothing: the argument keeps the name the
        // EXTENDED_TYPE hint suggests, else none (Arg n).
        (
            "colour",
            r#""TYPE":"fff","ACCESS":3,"VALUE":[0,0,0],"RANGE":{"MIN":0,"MAX":1},"EXTENDED_TYPE":["color.rgb.r","color.rgb.g",null],"ARGUMENT_NAMES":["red",null," "]"#,
        ),
    ]));
    assert_eq!(
        argument_names(&event(&mapping, "play").fields),
        ["folder", "density", "gain", "fade", "play2end"]
    );
    let colour = &parameter(&mapping, "colour").fields;
    assert_eq!(argument_names(colour), ["red", "G", ""]);
    assert_eq!(colour[2].display_name(2), "Arg 3");
    assert!(
        !mapping
            .notices
            .iter()
            .any(|n| n.code == NoticeCode::ArgumentNamesShape),
        "{:?}",
        mapping.notices
    );
}

#[test]
fn each_overload_names_its_own_arguments_and_inherits_none() {
    let mapping = all_forms(&root(&[(
        "gain",
        r#""TYPE":"f","ACCESS":3,"VALUE":[1.0],"RANGE":[{"MIN":0,"MAX":1}],"ARGUMENT_NAMES":["value"],
           "OVERLOADS":[
             {"TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["to","duration_ms"]},
             {"TYPE":"fff","ACCESS":2,"ARGUMENT_NAMES":["from","to","duration_ms"]},
             {"TYPE":"i","ACCESS":2}
           ]"#,
    )]));
    assert_eq!(
        argument_names(&parameter(&mapping, "gain").fields),
        ["value"]
    );
    assert_eq!(
        argument_names(&event(&mapping, "gain_ff").fields),
        ["to", "duration_ms"]
    );
    assert_eq!(
        argument_names(&event(&mapping, "gain_fff").fields),
        ["from", "to", "duration_ms"]
    );
    // The owner's one name is for its own `f`, not for an overload's argument.
    assert_eq!(argument_names(&event(&mapping, "gain_i").fields), [""]);
}

#[test]
fn a_places_x_and_y_side_by_side_import_as_an_xy() {
    const X: &str = r#""position.cartesian.x""#;
    const Y: &str = r#""position.cartesian.y""#;
    let form = |tag: &str, range: &str, hints: &[&str]| {
        let values = vec!["0"; tag.len()].join(",");
        let hints = hints.join(",");
        format!(
            r#""TYPE":"{tag}","ACCESS":3,"VALUE":[{values}],"RANGE":[{range}],"EXTENDED_TYPE":[{hints}]"#
        )
    };
    let unit = |count: usize| vec![r#"{"MIN":-1,"MAX":1}"#; count].join(",");
    let open = format!(r#"{},{{"MIN":0}}"#, unit(1));
    let options = format!(r#"{},{{"VALS":[0,1]}}"#, unit(1));
    let cases = [
        ("place", form("ff", &unit(2), &[X, Y]), vec![0]),
        // An Int beside a Float, after another argument and before a z.
        (
            "room",
            form(
                "ffif",
                &unit(4),
                &["null", X, Y, r#""position.cartesian.z""#],
            ),
            vec![1],
        ),
        ("two", form("ffff", &unit(4), &[X, Y, X, Y]), vec![0, 2]),
        // Two floats say nothing by themselves.
        ("plain", form("ff", &unit(2), &["null", "null"]), vec![]),
        ("turned", form("ff", &unit(2), &[Y, X]), vec![]),
        ("apart", form("fff", &unit(3), &[X, "null", Y]), vec![]),
        // An end the receiver doesn't give, and an axis of options.
        ("open", form("ff", &open, &[X, Y]), vec![]),
        ("options", form("ff", &options, &[X, Y]), vec![]),
    ];
    let nodes: Vec<_> = cases.iter().map(|(k, f, _)| (*k, f.as_str())).collect();
    let text = root(&nodes);
    let mapping = mapped(&text);
    let xy = JointControl::new(JointKind::Xy, 2);
    assert_eq!(xy.lane, JointLane::One, "a clip gives it one lane");
    for (key, _, firsts) in &cases {
        let fields = &parameter(&mapping, key).fields;
        let found: Vec<_> = JointControl::all(fields).collect();
        let expected: Vec<_> = firsts.iter().map(|&first| (first, &xy)).collect();
        assert_eq!(found, expected, "{key}");
        assert_eq!(FieldDef::validate_fields(fields, true), Ok(()), "{key}");
    }
    // An event's arguments take none.
    let events = with(&text, &[choose("/place", "ff", Category::Event)]);
    assert_eq!(
        JointControl::all(&event(&events, "place").fields).count(),
        0
    );
}

#[test]
fn a_colours_channels_side_by_side_import_as_a_swatch() {
    let form = |tag: &str, range: &str, hints: &[&str]| {
        let values = vec!["0"; tag.len()].join(",");
        let ranges = vec![range; tag.len()].join(",");
        let hints: Vec<_> = hints.iter().map(|hint| format!("\"{hint}\"")).collect();
        let hints = hints.join(",");
        format!(
            r#""TYPE":"{tag}","ACCESS":3,"VALUE":[{values}],"RANGE":[{ranges}],"EXTENDED_TYPE":[{hints}]"#
        )
    };
    const RGB: [&str; 3] = ["color.rgb.r", "color.rgb.g", "color.rgb.b"];
    const RGBA: [&str; 4] = [
        "color.rgba.r",
        "color.rgba.g",
        "color.rgba.b",
        "color.rgba.a",
    ];
    let [r, g, b] = RGB;
    let (unit, byte) = (r#"{"MIN":0,"MAX":1}"#, r#"{"MIN":0,"MAX":255}"#);
    let cases = [
        ("float", form("fff", unit, &RGB), vec![(0, 3)]),
        ("byte", form("iii", byte, &RGB), vec![(0, 3)]),
        ("clear", form("ffff", unit, &RGBA), vec![(0, 4)]),
        ("solid", form("fff", unit, &RGBA[..3]), vec![(0, 3)]),
        // A dimmer beside a colour keeps its own slider.
        ("lamp", form("ffff", unit, &[r, g, b, "x"]), vec![(0, 3)]),
        (
            "pair",
            form("ffffff", unit, &[r, g, b, r, g, b]),
            vec![(0, 3), (3, 3)],
        ),
        ("turned", form("fff", unit, &[b, g, r]), vec![]),
        ("mixed", form("fff", unit, &[r, g, RGBA[2]]), vec![]),
        ("two", form("ff", unit, &RGB[..2]), vec![]),
        ("open", form("fff", r#"{"MIN":0}"#, &RGB), vec![]),
        // A whole number from 0 to 1 is a switch.
        ("bits", form("iii", unit, &RGB), vec![]),
    ];
    let nodes: Vec<_> = cases.iter().map(|(k, f, _)| (*k, f.as_str())).collect();
    let mapping = mapped(&root(&nodes));
    let swatch = JointKind::Colour(ColourControl::new(ColourSize::Swatch));
    for (key, _, runs) in &cases {
        let fields = &parameter(&mapping, key).fields;
        let found: Vec<_> = JointControl::all(fields)
            .map(|(first, joint)| (first, joint.clone()))
            .collect();
        let expected: Vec<_> = (runs.iter())
            .map(|&(first, count)| (first, JointControl::new(swatch, count)))
            .collect();
        assert_eq!(found, expected, "{key}");
        assert_eq!(FieldDef::validate_fields(fields, true), Ok(()), "{key}");
    }
}

#[test]
fn argument_names_of_the_wrong_shape_keep_qtables_names_with_one_notice_each() {
    let mapping = all_forms(&root(&[
        // Too short, too long.
        ("short", r#""TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["a"]"#),
        (
            "long",
            r#""TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":["a","b"]"#,
        ),
        // An entry that is not a string or null, a nested array among them.
        (
            "number",
            r#""TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["a",2]"#,
        ),
        (
            "nested",
            r#""TYPE":"ff","ACCESS":2,"ARGUMENT_NAMES":["a",["b"]]"#,
        ),
        // Not an array: a single name is no shorthand for every argument.
        ("single", r#""TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":"a""#),
        (
            "object",
            r#""TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":{"a":1}"#,
        ),
        // A wrong list beside a good hint still leaves the hint's name.
        (
            "hinted",
            r#""TYPE":"ff","ACCESS":2,"EXTENDED_TYPE":["position.cartesian.x","position.cartesian.y"],"ARGUMENT_NAMES":["a"]"#,
        ),
        // A bad list on an overload costs only that form its names.
        (
            "split",
            r#""TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":["level"],"OVERLOADS":[{"TYPE":"ff","ARGUMENT_NAMES":[1,2]}]"#,
        ),
    ]));
    // Every form is still imported.
    assert!(mapping.skipped.is_empty(), "{:?}", mapping.skipped);
    for key in ["short", "number", "nested"] {
        assert_eq!(
            argument_names(&event(&mapping, key).fields),
            ["", ""],
            "{key}"
        );
    }
    for key in ["long", "single", "object"] {
        assert_eq!(argument_names(&event(&mapping, key).fields), [""], "{key}");
    }
    assert_eq!(
        argument_names(&event(&mapping, "hinted").fields),
        ["X", "Y"]
    );
    assert_eq!(argument_names(&event(&mapping, "split").fields), ["level"]);
    assert_eq!(
        argument_names(&event(&mapping, "split_ff").fields),
        ["", ""]
    );
    let shape: Vec<_> = mapping
        .notices
        .iter()
        .filter(|n| n.code == NoticeCode::ArgumentNamesShape)
        .map(|n| (n.path.as_str(), n.form.as_deref()))
        .collect();
    assert_eq!(
        shape,
        [
            ("/short", Some("ff")),
            ("/long", Some("f")),
            ("/number", Some("ff")),
            ("/nested", Some("ff")),
            ("/single", Some("f")),
            ("/object", Some("f")),
            ("/hinted", Some("ff")),
            ("/split", Some("ff")),
        ]
    );
    // One cause, so the report groups them on one line: no particulars that would split it.
    assert!(
        mapping
            .notices
            .iter()
            .filter(|n| n.code == NoticeCode::ArgumentNamesShape)
            .all(|n| n.detail.is_empty())
    );
}

#[test]
fn argument_names_are_named_when_extensions_do_not_advertise_them() {
    let text = root(&[("x", r#""TYPE":"f","ACCESS":2,"ARGUMENT_NAMES":["level"]"#)]);
    let unadvertised = |extensions: &str| {
        map(&tree(&text), Some(&info(extensions)), &endpoint(), &[], &[])
            .notices
            .into_iter()
            .find(|n| n.code == NoticeCode::ExtensionsNotAdvertised)
            .map(|n| n.detail)
    };
    assert_eq!(
        unadvertised(r#"{"EXTENSIONS":{"ACCESS":true}}"#).as_deref(),
        Some("ARGUMENT_NAMES")
    );
    assert_eq!(
        unadvertised(r#"{"EXTENSIONS":{"ACCESS":true,"ARGUMENT_NAMES":true}}"#),
        None
    );
    // Read all the same.
    let mapping = map(
        &tree(&text),
        Some(&info(r#"{"EXTENSIONS":{}}"#)),
        &endpoint(),
        &[],
        &[],
    );
    assert_eq!(argument_names(&event(&mapping, "x").fields), ["level"]);
}

// ---- Cost ----
//
// A receiver's tree is untrusted and can be large (a 2 MiB reply holds tens of thousands of
// nodes). Each input below took tens of seconds in a debug build while the walk was quadratic in
// it, and takes well under a second now; the bound leaves a wide margin for a loaded machine.

fn within_bound(what: &str, run: impl FnOnce() -> Mapping) -> Mapping {
    let start = std::time::Instant::now();
    let mapping = run();
    let elapsed = start.elapsed();
    assert!(
        elapsed < std::time::Duration::from_secs(5),
        "{what} took {elapsed:?}"
    );
    mapping
}

#[test]
fn many_addresses_with_one_key_cost_linear_time() {
    // Names without ASCII letters or digits (here, Arabic-Indic numerals) all slug to `p_entry`.
    let n = 30_000;
    let names: Vec<String> = (0..n)
        .map(|i| {
            i.to_string()
                .chars()
                .map(|d| char::from_u32(0x0660 + d.to_digit(10).unwrap()).unwrap())
                .collect()
        })
        .collect();
    let children: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), r#""TYPE":"","ACCESS":2"#))
        .collect();
    let text = root(&children);
    let tree = tree(&text);
    let mapping = within_bound("30,000 clashing keys", || {
        map(&tree, None, &endpoint(), &[], &[])
    });
    let keys = keys(&mapping);
    assert_eq!(keys.len(), n);
    assert_eq!(
        (keys[0], keys[1], keys[n - 1]),
        ("p_entry", "p_entry_2", "p_entry_30000")
    );
}

#[test]
fn many_overrides_cost_linear_time() {
    let n = 80_000;
    let names: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    let children: Vec<(&str, &str)> = names
        .iter()
        .map(|name| (name.as_str(), r#""TYPE":"","ACCESS":2"#))
        .collect();
    let text = root(&children);
    let tree = tree(&text);
    let overrides: Vec<CategoryOverride> = names
        .iter()
        .map(|name| choose(&format!("/{name}"), "", Category::Event))
        .collect();
    let mapping = within_bound("80,000 overrides", || {
        map(&tree, None, &endpoint(), &overrides, &[])
    });
    assert!(
        mapping
            .definition
            .events
            .iter()
            .all(|e| e.source.as_ref().unwrap().category == CategorySource::User)
    );
}

#[test]
fn many_forms_at_one_address_cost_linear_time() {
    // Distinct TYPEs of `f`, `i` and `s`, eleven letters each.
    let n = 100_000;
    let forms: Vec<String> = (0..n)
        .map(|mut i| {
            (0..11)
                .map(|_| {
                    let c = ['f', 'i', 's'][i % 3];
                    i /= 3;
                    c
                })
                .collect::<String>()
        })
        .map(|tag| format!(r#"{{"TYPE":"{tag}","ACCESS":2}}"#))
        .collect();
    let text = format!(
        r#"{{"FULL_PATH":"/","CONTENTS":{{"x":{{"FULL_PATH":"/x","TYPE":"","ACCESS":2,"OVERLOADS":[{}]}}}}}}"#,
        forms.join(",")
    );
    let ticked = every_overload(&text);
    let tree = tree(&text);
    let mapping = within_bound("100,000 forms at one address, all ticked", || {
        map(&tree, None, &endpoint(), &[], &ticked)
    });
    assert_eq!(mapping.definition.events.len(), n + 1);
    assert_eq!(mapping.forms[0].forms.len(), n + 1);
}
