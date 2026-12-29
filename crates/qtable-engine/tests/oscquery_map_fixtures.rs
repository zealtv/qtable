//! The OSCQuery mapping against every paired fixture case: each case's tree and `HOST_INFO`
//! (`tests/fixtures/oscquery/<case>.json`) map to the Surface definition, skipped forms, notices
//! and proposed Output its stored expectation (`tests/fixtures/oscquery/mapping/<case>.json`)
//! states.
//!
//! The expectations were copied unchanged from the paired cases of the import mapping rules
//! accepted on 2026-12-06. Where those rules and a case disagree, the mapping follows the rules, and `adjust` below changes
//! the expectation in one named, checked place, so a departure is never a loose comparison.

use std::fs;
use std::path::{Path, PathBuf};

use qtable_engine::model::{
    CategorySource, Control, CurrentValue, DefinitionData, EnumOption, FieldDef, FieldType,
    OscAddress, OscArgument, RangeEnd, SeedSource, SurfaceValues, TriggerEncoding, UdpMode,
};
use qtable_engine::oscquery::json::{self, Json};
use qtable_engine::oscquery::{
    Category, CategoryOverride, Endpoint, HostInfo, Mapping, SourceTree, map,
};

const MAX_DEPTH: usize = 64;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/oscquery")
}

fn read(path: &Path) -> Json {
    let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    json::parse(&text, MAX_DEPTH).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Every case with a stored expectation.
fn case_names() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(fixture_dir().join("mapping"))
        .expect("mapping fixture directory")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

struct Case {
    name: String,
    tree: SourceTree,
    host_info: HostInfo,
    endpoint: Endpoint,
    overrides: Vec<CategoryOverride>,
    expected: Json,
}

fn load(name: &str) -> Case {
    let source = read(&fixture_dir().join(format!("{name}.json")));
    let paired = read(&fixture_dir().join(format!("mapping/{name}.json")));
    let tree = SourceTree::from_json(source.get("tree").expect("tree").clone())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let host_info = HostInfo::from_json(source.get("host_info").expect("host_info").clone())
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    let context = paired.get("context").expect("context");
    let endpoint = Endpoint::new(
        context.get("http_host").unwrap().as_str().unwrap(),
        context.get("http_port").unwrap().as_u64().unwrap() as u16,
    );
    let overrides = paired
        .get("category_overrides")
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|o| CategoryOverride {
            full_path: o.get("full_path").unwrap().as_str().unwrap().into(),
            form: o.get("form").unwrap().as_str().unwrap().into(),
            category: match o.get("category").unwrap().as_str().unwrap() {
                "event" => Category::Event,
                "parameter" => Category::Parameter,
                other => panic!("{name}: category {other}"),
            },
        })
        .collect();
    let mut expected = paired.get("expected").expect("expected").clone();
    adjust(name, &mut expected);
    Case {
        name: name.into(),
        tree,
        host_info,
        endpoint,
        overrides,
        expected,
    }
}

fn mapped(case: &Case) -> Mapping {
    map(
        &case.tree,
        Some(&case.host_info),
        &case.endpoint,
        &case.overrides,
        &[],
    )
}

// ---- Where the mapping follows the accepted rules over a stored case ----

fn object_mut<'a>(value: &'a mut Json, key: &str) -> &'a mut Json {
    match value {
        Json::Object(members) => {
            &mut members
                .iter_mut()
                .find(|(k, _)| k == key)
                .unwrap_or_else(|| panic!("no member {key}"))
                .1
        }
        _ => panic!("not an object looking for {key}"),
    }
}

fn array_mut(value: &mut Json) -> &mut Vec<Json> {
    match value {
        Json::Array(items) => items,
        _ => panic!("not an array"),
    }
}

fn string(text: &str) -> Json {
    Json::String(text.into())
}

fn notice(path: &str, code: &str) -> Json {
    Json::Object(vec![
        ("path".into(), string(path)),
        ("code".into(), string(code)),
    ])
}

/// Decided 2026-12-08, after the first live imports, over the accepted inference table ("ACCESS
/// 3, with or without VALUE | Parameter"): a form with no usable `VALUE` is an event whatever its
/// ACCESS, so every parameter starts from a value its receiver reported. Moves the case's
/// parameter at `path` to `at` in its events, as an event holds it: a trigger encoding instead
/// of a send mode, and a number the receiver gave no range keeps none (the accepted rule "an
/// unconstrained event number keeps range None").
fn into_event(case: &str, expected: &mut Json, path: &str, at: usize) {
    let target = object_mut(expected, "target");
    let parameters = array_mut(object_mut(target, "parameters"));
    let index = parameters
        .iter()
        .position(|p| p.get("path") == Some(&string(path)))
        .unwrap_or_else(|| panic!("{case}: {path} is no longer a parameter; drop its move"));
    let Json::Object(mut members) = parameters.remove(index) else {
        panic!("{case}: {path} is not an object")
    };
    members.retain(|(key, _)| key != "send_mode");
    members.push(("trigger_encoding".into(), string("Bare")));
    let mut entry = Json::Object(members);
    for field in array_mut(object_mut(&mut entry, "fields")) {
        let source = object_mut(field, "source");
        let ends = object_mut(source, "synthetic_bounds");
        if *ends == Json::Array(vec![string("MIN"), string("MAX")]) {
            *ends = Json::Array(Vec::new());
            *object_mut(field, "range") = Json::Null;
        }
    }
    array_mut(object_mut(target, "events")).insert(at, entry);
}

/// Removes the case's notice `code` at `path`, which must be there.
fn drop_notice(case: &str, expected: &mut Json, path: &str, code: &str) {
    let notices = array_mut(object_mut(expected, "notices"));
    let gone = notice(path, code);
    let before = notices.len();
    notices.retain(|n| *n != gone);
    assert_eq!(
        notices.len(),
        before - 1,
        "{case}: its {code} notice at {path} is gone; drop its removal"
    );
}

/// The departures from stored cases, each with its reason. Each one checks that the
/// case still says what it departs from, so a corrected case fails here rather than passing by
/// accident.
fn adjust(case: &str, expected: &mut Json) {
    match case {
        // The mapping rules (accepted 2026-12-06) key arguments `arg_1`, `arg_2`, … by signature position. The case
        // gives the two arguments of `/readwrite` and of `/shorthand` the same key, `arg_2`,
        // which the model refuses ("duplicate argument key").
        "inference-and-shorthand" => {
            let parameters = object_mut(object_mut(expected, "target"), "parameters");
            for parameter in array_mut(parameters) {
                let fields = array_mut(object_mut(parameter, "fields"));
                if fields.len() < 2 {
                    continue;
                }
                assert!(
                    fields
                        .iter()
                        .all(|f| f.get("key") == Some(&string("arg_2"))),
                    "inference-and-shorthand: the duplicate arg_2 keys are gone; drop this adjustment"
                );
                for (index, field) in fields.iter_mut().enumerate() {
                    *object_mut(field, "key") = string(&format!("arg_{}", index + 1));
                }
            }
            // No VALUE: events (`into_event`). `/writeonly` already was one.
            into_event(case, expected, "/absent", 0);
            into_event(case, expected, "/readwrite", 1);
        }
        "critical" => into_event(case, expected, "/important", 0),
        "spec-placeholder" => {
            into_event(case, expected, "/asdf", 0);
            // An event's unbounded numbers take no synthesized range, so no notice says so.
            let notices = array_mut(object_mut(expected, "notices"));
            let gone = notice("/asdf", "synthesized_bounds");
            let before = notices.len();
            notices.retain(|n| *n != gone);
            assert_eq!(
                notices.len(),
                before - 1,
                "spec-placeholder: drop the notice's removal"
            );
        }
        // Decided 2026-12-09 (overloads off by default): a node imports its own form only, and
        // an overload when the user ticks it; this case ticks none. The rules made the `fs`
        // command an event "x (fs)" beside the parameter and kept `fi` as an alternative value
        // form; now `/p/x` makes one entry, the parameter, whose key needs no form, and its
        // overloads are only offered.
        "dashboard-overloads" => {
            let target = object_mut(expected, "target");
            let events = array_mut(object_mut(target, "events"));
            assert_eq!(
                events.len(),
                1,
                "dashboard-overloads: the fs event is gone; drop its removal"
            );
            events.clear();
            let parameter = &mut array_mut(object_mut(target, "parameters"))[0];
            let key = object_mut(parameter, "key");
            assert_eq!(
                *key,
                string("p_x_f"),
                "dashboard-overloads: drop the key's change"
            );
            *key = string("p_x");
            drop_notice(case, expected, "/p/x", "alternate_value_form_retained");
        }
        // Decided 2026-12-09: overloads nobody ticked are not weighed for import, so a malformed
        // one is no longer reported skipped (the mapping's forms list says why it can't be
        // ticked). The `T` primary imports as before.
        "invalid-overloads" => {
            let skipped = array_mut(object_mut(expected, "skipped"));
            assert_eq!(skipped.len(), 3, "invalid-overloads: drop this adjustment");
            skipped.clear();
        }
        // Decided 2026-12-28: `r` imports as one Colour, so the primary stands for itself where the
        // case has its overload `ffff` in its stead. `ffff` and `iiii`, unticked, are only offered.
        "spec-colour" => {
            array_mut(object_mut(expected, "skipped")).clear();
            for code in [
                "parameter_overload_selected",
                "alternate_value_form_retained",
            ] {
                drop_notice(case, expected, "/colour", code);
            }
            let parameters = array_mut(object_mut(object_mut(expected, "target"), "parameters"));
            let parameter = &mut parameters[0];
            assert_eq!(parameter.get("source_type"), Some(&string("ffff")));
            *object_mut(parameter, "source_type") = string("r");
            *object_mut(object_mut(parameter, "origin"), "form") = string("r");
            // Its VALUE there is "#FA6432FF".
            let one = json::parse(
                r##"[{"key":"arg_1","name":"","description":"","value_type":"Colour",
                "control":"Colour","range":null,"options":[],
                "default":{"type":"Colour","value":"#FA6432"},"value":4200870655.0,"text":null,
                "threshold":0.0,"source":{"unit":null,"extended_type":null,"clipmode":null,
                "synthetic_bounds":[],"seed_source":"observed"}}]"##,
                16,
            );
            *object_mut(parameter, "fields") = one.unwrap();
        }
        // Decided 2026-12-28: the same type with no VALUE is an event.
        "unsupported-forms" => {
            let skipped = array_mut(object_mut(expected, "skipped"));
            let before = skipped.len();
            skipped.retain(|s| s.get("source_type") != Some(&string("r")));
            assert_eq!(skipped.len(), before - 1, "one `r` was skipped");
            let event = json::parse(
                r##"{"key":"type_5","name":"type-5","description":"","path":"/type-5",
                "address_kind":"Absolute","source_type":"r",
                "origin":{"full_path":"/type-5","form":"r"},"category_source":"Import",
                "fields":[{"key":"arg_1","name":"","description":"","value_type":"Colour",
                "control":"Colour","range":null,"options":[],
                "default":{"type":"Colour","value":"#000000"},"value":255.0,"text":null,
                "threshold":0.0,"source":{"unit":null,"extended_type":null,"clipmode":null,
                "synthetic_bounds":[],"seed_source":"synthesized"}}],
                "trigger_encoding":"Bare"}"##,
                16,
            );
            let target = object_mut(expected, "target");
            array_mut(object_mut(target, "events")).push(event.unwrap());
            array_mut(object_mut(expected, "notices"))
                .push(notice("/type-5", "category_low_confidence"));
        }
        // These ACCESS 3 forms have no VALUE (or `{}`, "no value yet"), so they are events
        // (`into_event`), and their category is a low-confidence guess, as `/readwrite` and
        // `/important` in other cases are. The case lists only its seed notices. `/outside`'s
        // VALUE lies outside its RANGE, so no parameter could hold it: an event too (decided
        // 2026-12-08), still with its `value_seed_replaced`.
        "ranges-and-seeds" => {
            for (at, path) in [
                "/min-only",
                "/constant",
                "/singleton",
                "/outside",
                "/duplicate",
                "/no-current",
            ]
            .into_iter()
            .enumerate()
            {
                into_event(case, expected, path, at);
            }
            let notices = array_mut(object_mut(expected, "notices"));
            for path in [
                "/min-only",
                "/constant",
                "/singleton",
                "/outside",
                "/duplicate",
                "/no-current",
            ] {
                let added = notice(path, "category_low_confidence");
                assert!(
                    !notices.contains(&added),
                    "ranges-and-seeds: {path} now has its low-confidence notice; drop it here"
                );
                notices.push(added);
            }
        }
        // The mapping rules (accepted 2026-12-06): "consume valid supplied attributes even if the capability map omitted
        // them, and report the advertisement mismatch as a notice". This HOST_INFO's EXTENSIONS
        // leaves out ACCESS, VALUE, RANGE, TAGS and CLIPMODE, which `/position` uses.
        "semantic-hints" => {
            let notices = array_mut(object_mut(expected, "notices"));
            let added = notice("/", "extensions_not_advertised");
            assert!(
                !notices.contains(&added),
                "semantic-hints: drop this adjustment"
            );
            notices.push(added);
        }
        // Decided 2026-12-08, before names froze into saved sets: an entry whose last segment
        // another address shares takes parent segments until its name is unique, so `/a/b` and
        // `/other/b` no longer both read "b". `/A/B` reads "B", already apart.
        "path-keys" => {
            for (path, name) in [("/a/b", "a b"), ("/other/b", "other b")] {
                let events = object_mut(object_mut(expected, "target"), "events");
                let event = array_mut(events)
                    .iter_mut()
                    .find(|e| e.get("path") == Some(&string(path)))
                    .unwrap_or_else(|| panic!("path-keys: no event at {path}"));
                let stored = object_mut(event, "name");
                assert_eq!(
                    *stored,
                    string("b"),
                    "path-keys: {path}'s name changed; drop this"
                );
                *stored = string(name);
            }
        }
        _ => {}
    }
}

// ---- The mapping, written in the stored cases' shape ----

fn number(value: f64) -> Json {
    assert!(value.is_finite());
    Json::Number(format!("{value:?}"))
}

fn typed(argument: &OscArgument) -> Json {
    let (kind, value) = match argument {
        OscArgument::Float(v) => ("Float", number(f64::from(*v))),
        OscArgument::Int(v) => ("Int", number(f64::from(*v))),
        OscArgument::Bool(v) => ("Bool", Json::Bool(*v)),
        OscArgument::String(v) => ("String", string(v)),
        OscArgument::Colour(v) => ("Colour", string(&v.to_string())),
    };
    Json::Object(vec![("type".into(), string(kind)), ("value".into(), value)])
}

fn option_json(option: &EnumOption) -> Json {
    Json::Object(vec![
        ("label".into(), string(&option.label)),
        ("value".into(), typed(&option.value)),
    ])
}

fn optional_string(text: &Option<String>) -> Json {
    text.as_deref().map_or(Json::Null, string)
}

fn field_json(field: &FieldDef, current: Option<&CurrentValue>) -> Json {
    let source = field
        .source
        .as_ref()
        .expect("an imported argument records its source");
    let (value, text) = match current.expect("a seeded current value") {
        CurrentValue::Number(v) => (number(*v), Json::Null),
        CurrentValue::Text(t) => (Json::Null, string(t)),
    };
    let kind = match field.value_type {
        FieldType::Float => "Float",
        FieldType::Int => "Int",
        FieldType::Bool => "Bool",
        FieldType::String => "String",
        FieldType::Colour => "Colour",
    };
    let control = match field.control {
        Control::Slider => "Slider",
        Control::Dial => "Dial",
        Control::NumberBox => "NumberBox",
        Control::Toggle => "Toggle",
        Control::Enum => "Enum",
        Control::Text => "Text",
        Control::Colour => "Colour",
    };
    Json::Object(vec![
        ("key".into(), string(&field.key.0)),
        ("name".into(), string(&field.name)),
        ("description".into(), string(&field.description)),
        ("value_type".into(), string(kind)),
        ("control".into(), string(control)),
        (
            "range".into(),
            field
                .range
                .map_or(Json::Null, |[a, b]| Json::Array(vec![number(a), number(b)])),
        ),
        (
            "options".into(),
            Json::Array(field.options.iter().map(option_json).collect()),
        ),
        ("default".into(), typed(&field.default)),
        ("value".into(), value),
        ("text".into(), text),
        ("threshold".into(), number(field.threshold)),
        (
            "source".into(),
            Json::Object(vec![
                ("unit".into(), optional_string(&source.unit)),
                (
                    "extended_type".into(),
                    optional_string(&source.extended_type),
                ),
                ("clipmode".into(), optional_string(&source.clipmode)),
                (
                    "synthetic_bounds".into(),
                    Json::Array(
                        source
                            .synthetic_bounds
                            .iter()
                            .map(|end| {
                                string(match end {
                                    RangeEnd::Min => "MIN",
                                    RangeEnd::Max => "MAX",
                                })
                            })
                            .collect(),
                    ),
                ),
                (
                    "seed_source".into(),
                    string(match source.seed_source {
                        SeedSource::Observed => "observed",
                        SeedSource::Synthesized => "synthesized",
                    }),
                ),
            ]),
        ),
    ])
}

#[allow(clippy::too_many_arguments)]
fn entry_json(
    key: &str,
    name: &str,
    description: &str,
    path: &OscAddress,
    source: &qtable_engine::model::EntrySource,
    fields: &[FieldDef],
    values: &SurfaceValues,
    last: (&str, Json),
) -> Json {
    let OscAddress::Absolute(path) = path else {
        panic!("{key}: an imported address is absolute");
    };
    let entry = qtable_engine::model::EntryKey(key.into());
    Json::Object(vec![
        ("key".into(), string(key)),
        ("name".into(), string(name)),
        ("description".into(), string(description)),
        ("path".into(), string(path)),
        ("address_kind".into(), string("Absolute")),
        ("source_type".into(), string(&source.source_type)),
        (
            "origin".into(),
            Json::Object(vec![
                ("full_path".into(), string(&source.origin.full_path)),
                ("form".into(), string(&source.origin.form)),
            ]),
        ),
        (
            "category_source".into(),
            string(match source.category {
                CategorySource::Import => "Import",
                CategorySource::User => "User",
            }),
        ),
        (
            "fields".into(),
            Json::Array(
                fields
                    .iter()
                    .map(|f| field_json(f, values.get(&entry, &f.key)))
                    .collect(),
            ),
        ),
        (last.0.into(), last.1),
    ])
}

fn surface_json(definition: &DefinitionData) -> Json {
    let mut values = SurfaceValues::default();
    values.seed_all(definition);
    let parameters = definition
        .parameters
        .iter()
        .map(|p| {
            entry_json(
                &p.key.0,
                &p.name,
                &p.description,
                &p.path,
                p.source.as_ref().expect("imported"),
                &p.fields,
                &values,
                ("send_mode", string(&format!("{:?}", p.send_mode))),
            )
        })
        .collect();
    let events = definition
        .events
        .iter()
        .map(|e| {
            entry_json(
                &e.key.0,
                &e.name,
                &e.description,
                &e.path,
                e.source.as_ref().expect("imported"),
                &e.fields,
                &values,
                (
                    "trigger_encoding",
                    string(match e.trigger_encoding {
                        TriggerEncoding::Bare => "Bare",
                        TriggerEncoding::Nil => "Nil",
                        TriggerEncoding::Impulse => "Impulse",
                    }),
                ),
            )
        })
        .collect();
    Json::Object(vec![
        // A definition has no Target Path: an imported Surface's starts empty (decided 2026-12-06).
        ("path".into(), string("")),
        ("description".into(), string(&definition.description)),
        ("parameters".into(), Json::Array(parameters)),
        ("events".into(), Json::Array(events)),
    ])
}

fn mapping_json(mapping: &Mapping) -> Json {
    let skipped = mapping
        .skipped
        .iter()
        .map(|s| {
            Json::Object(vec![
                ("path".into(), string(&s.path)),
                ("source_type".into(), optional_string(&s.source_type)),
                ("reason".into(), string(s.reason.code())),
            ])
        })
        .collect();
    let notices = mapping
        .notices
        .iter()
        .map(|n| notice(&n.path, n.code.code()))
        .collect();
    let output = mapping.output.as_ref().map_or(Json::Null, |o| {
        Json::Object(vec![
            ("name".into(), string(&o.name)),
            ("host".into(), string(&o.destination.host)),
            ("port".into(), number(f64::from(o.destination.port))),
            (
                "mode".into(),
                string(match o.destination.mode {
                    UdpMode::Unicast => "Unicast",
                    UdpMode::Broadcast => "Broadcast",
                }),
            ),
            // An Output's Path lives on its track; the importer proposes it empty (decided 2026-12-06).
            ("path".into(), string("")),
        ])
    });
    Json::Object(vec![
        ("target".into(), surface_json(&mapping.definition)),
        ("skipped".into(), Json::Array(skipped)),
        ("notices".into(), Json::Array(notices)),
        ("output".into(), output),
    ])
}

// ---- Comparison ----

/// Every difference between `expected` and `actual`, by where it is. Objects compare by key
/// whatever their member order; numbers compare by value (`0` equals `0.0`); `notices` compare as
/// a multiset, since the rules give them no order.
fn differences(at: &str, expected: &Json, actual: &Json, out: &mut Vec<String>) {
    match (expected, actual) {
        (Json::Number(a), Json::Number(b)) => {
            let (x, y) = (a.parse::<f64>().unwrap(), b.parse::<f64>().unwrap());
            if x != y {
                out.push(format!("{at}: expected {a}, got {b}"));
            }
        }
        (Json::Object(a), Json::Object(b)) => {
            for (key, value) in a {
                match b.iter().find(|(k, _)| k == key) {
                    Some((_, other)) => differences(&format!("{at}.{key}"), value, other, out),
                    None => out.push(format!("{at}: missing {key}")),
                }
            }
            for (key, _) in b {
                if !a.iter().any(|(k, _)| k == key) {
                    out.push(format!("{at}: unexpected {key}"));
                }
            }
        }
        (Json::Array(a), Json::Array(b)) if at.ends_with(".notices") => {
            let mut left: Vec<String> = a.iter().map(Json::to_json_string).collect();
            let mut right: Vec<String> = b.iter().map(Json::to_json_string).collect();
            left.sort();
            right.sort();
            if left != right {
                out.push(format!("{at}: expected {left:?}, got {right:?}"));
            }
        }
        (Json::Array(a), Json::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!(
                    "{at}: expected {} items, got {}: {}",
                    a.len(),
                    b.len(),
                    actual.to_json_string()
                ));
                return;
            }
            for (index, (x, y)) in a.iter().zip(b).enumerate() {
                differences(&format!("{at}[{index}]"), x, y, out);
            }
        }
        _ if expected == actual => {}
        _ => out.push(format!(
            "{at}: expected {}, got {}",
            expected.to_json_string(),
            actual.to_json_string()
        )),
    }
}

#[test]
fn there_are_twenty_two_paired_cases() {
    assert_eq!(case_names().len(), 22, "{:?}", case_names());
}

#[test]
fn every_case_maps_to_its_stored_expectation() {
    let mut failures = Vec::new();
    for name in case_names() {
        let case = load(&name);
        let actual = mapping_json(&mapped(&case));
        let mut found = Vec::new();
        differences(&case.name, &case.expected, &actual, &mut found);
        failures.extend(found);
    }
    assert!(
        failures.is_empty(),
        "{} differences:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn every_mapped_definition_passes_model_validation() {
    for name in case_names() {
        let case = load(&name);
        let mapping = mapped(&case);
        mapping
            .definition
            .validate()
            .unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}
