//! The OSCQuery reader against the fixture trees: every tree and `HOST_INFO` in
//! `tests/fixtures/oscquery/` reads, loses no attribute, and keeps what the import mapping needs.

use std::fs;
use std::path::{Path, PathBuf};

use qtable_engine::oscquery::json::{self, Json};
use qtable_engine::oscquery::{HostInfo, SourceNode, SourceTree};

const MAX_DEPTH: usize = 64;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/oscquery")
}

fn load(name: &str) -> Json {
    let text =
        fs::read_to_string(fixture_dir().join(format!("{name}.json"))).expect("read fixture");
    json::parse(&text, MAX_DEPTH).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The case names: every `*.json` in the fixture directory except the proposal's examples.
fn case_names() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(fixture_dir())
        .expect("fixture directory")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .map(|path| path.file_stem().unwrap().to_string_lossy().into_owned())
        .filter(|name| name != "spec-examples")
        .collect();
    names.sort();
    names
}

fn tree_of(name: &str) -> SourceTree {
    let case = load(name);
    SourceTree::from_json(case.get("tree").expect("tree").clone())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn host_info_of(name: &str) -> HostInfo {
    let case = load(name);
    HostInfo::from_json(case.get("host_info").expect("host_info").clone())
        .unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// The same value with every object's members sorted by key, so two values compare equal when
/// they differ only in member order.
fn canonical(value: &Json) -> Json {
    match value {
        Json::Array(items) => Json::Array(items.iter().map(canonical).collect()),
        Json::Object(members) => {
            let mut sorted: Vec<_> = members
                .iter()
                .map(|(k, v)| (k.clone(), canonical(v)))
                .collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            Json::Object(sorted)
        }
        other => other.clone(),
    }
}

/// Nodes under `value` through `CONTENTS`, counted straight from the JSON.
fn count_nodes(value: &Json) -> usize {
    1 + value
        .get("CONTENTS")
        .and_then(Json::as_object)
        .map_or(0, |children| {
            children.iter().map(|(_, c)| count_nodes(c)).sum()
        })
}

fn node<'a>(tree: &'a SourceTree, full_path: &str) -> &'a SourceNode {
    tree.root
        .walk()
        .find(|n| n.full_path() == Some(full_path))
        .unwrap_or_else(|| panic!("no node {full_path}"))
}

#[test]
fn reads_every_case_without_losing_an_attribute() {
    let names = case_names();
    assert_eq!(
        names.len(),
        22,
        "the mapping rules' 22 paired cases: {names:?}"
    );
    for name in &names {
        let case = load(name);
        let original = case.get("tree").unwrap();
        let tree = tree_of(name);
        assert_eq!(
            canonical(&tree.to_json()),
            canonical(original),
            "{name}: the source tree must keep every attribute"
        );
        assert_eq!(
            tree.root.walk().count(),
            count_nodes(original),
            "{name}: node count"
        );
        let host_info = host_info_of(name);
        assert_eq!(
            Json::Object(host_info.attributes().to_vec()),
            *case.get("host_info").unwrap(),
            "{name}: HOST_INFO keeps every key in order"
        );
    }
}

#[test]
fn reads_the_proposals_examples() {
    let examples = load("spec-examples");
    let nodes = examples.get("nodes").and_then(Json::as_array).unwrap();
    assert_eq!(nodes.len(), 3);
    for entry in nodes {
        let original = entry.get("tree").unwrap();
        let tree = SourceTree::from_json(original.clone()).expect("an example tree");
        assert_eq!(canonical(&tree.to_json()), canonical(original));
        assert_eq!(tree.root.walk().count(), count_nodes(original));
    }
    // Fragments have no FULL_PATH, and replies to attribute queries hold one attribute: both are
    // node-shaped objects, kept as they are.
    let fragments = examples.get("fragments").and_then(Json::as_array).unwrap();
    assert_eq!(fragments.len(), 3);
    for fragment in fragments {
        let tree =
            SourceTree::from_json(fragment.get("json").unwrap().clone()).expect("a fragment");
        assert_eq!(tree.root.full_path(), None);
    }
    let replies = examples
        .get("attribute_replies")
        .and_then(Json::as_array)
        .unwrap();
    let value_reply = replies[0].get("json").unwrap();
    assert_eq!(
        SourceTree::from_json(value_reply.clone())
            .unwrap()
            .root
            .value()
            .unwrap()
            .to_json_string(),
        "[0.5]"
    );
    let host_info = HostInfo::from_json(examples.get("host_info").unwrap().clone()).unwrap();
    assert_eq!(host_info.name(), Some("My Special Server"));
    assert!(host_info.supports("LISTEN") && host_info.supports("PATH_CHANGED"));
}

#[test]
fn spec_tree_keeps_its_attributes_and_host_info() {
    let tree = tree_of("spec-tree");
    assert_eq!(tree.root.description(), Some("root node"));
    assert_eq!(tree.root.access(), Some(0));
    assert_eq!(tree.root.contents().unwrap().len(), 3);
    let bar = node(&tree, "/bar");
    assert_eq!(bar.type_tag(), Some("ii"));
    assert_eq!(bar.access(), Some(3));
    assert_eq!(bar.value().unwrap().to_json_string(), "[4,51]");
    assert_eq!(
        bar.range().unwrap().to_json_string(),
        r#"[{"MIN":0,"MAX":50},{"MIN":51,"MAX":100}]"#
    );
    let qux = node(&tree, "/baz/qux");
    assert_eq!(
        qux.range().unwrap().to_json_string(),
        r#"[{"VALS":["empty","half-full","full"]}]"#
    );
    let foo = node(&tree, "/foo");
    assert_eq!(foo.access(), Some(1));
    assert_eq!(
        foo.range().unwrap().to_json_string(),
        r#"[{"MIN":0.0,"MAX":100.0}]"#,
        "1.0 stays 1.0"
    );

    let host_info = host_info_of("spec-tree");
    assert_eq!(host_info.name(), Some("My Special Server"));
    assert_eq!(host_info.extensions().map(|e| e.len()), Some(11));
    assert!(host_info.supports("CRITICAL") && !host_info.supports("PATH_RENAMED"));
}

#[test]
fn keeps_null_placeholders_and_unknown_attributes() {
    let placeholder = tree_of("spec-placeholder");
    assert_eq!(
        placeholder.root.unit().unwrap().to_json_string(),
        r#"["distance.m",null,"distance"]"#
    );

    let hints = tree_of("semantic-hints");
    let position = node(&hints, "/position");
    assert_eq!(
        position.clipmode().unwrap().to_json_string(),
        r#"["both","none",null]"#
    );
    assert_eq!(
        position.tags().unwrap().to_json_string(),
        r#"["geometry","position"]"#
    );
    let unknown: Vec<_> = position
        .unknown_attributes()
        .map(|(k, v)| (k.as_str(), v.to_json_string()))
        .collect();
    assert_eq!(
        unknown,
        [(
            "X_VENDOR",
            r#"{"note":"preserve unknown keys"}"#.to_string()
        )]
    );
    assert_eq!(hints.root.description(), Some("Receiver geometry"));
}

#[test]
fn keeps_every_overload_beside_its_owner() {
    let tree = tree_of("dashboard-overloads");
    let x = node(&tree, "/p/x");
    let forms: Vec<_> = x
        .overloads()
        .unwrap()
        .iter()
        .map(|o| o.type_tag().unwrap())
        .collect();
    assert_eq!(forms, ["fs", "fi", "ff"]);
    assert_eq!(x.type_tag(), Some("f"));
    let host_info = host_info_of("dashboard-overloads");
    assert_eq!(host_info.osc_transport(), Some("UDP"));
    assert!(host_info.osc_port().is_some());
}

#[test]
fn keeps_what_the_mapping_must_report() {
    let shape = tree_of("access-and-shape");
    // A container that is also a method.
    let parent = node(&shape, "/parent");
    assert_eq!(parent.type_tag(), Some("f"));
    assert_eq!(
        parent.contents().unwrap()[0].1.full_path(),
        Some("/parent/child")
    );
    // A missing TYPE is not an empty one; an out-of-range ACCESS comes back as written; the map key
    // and FULL_PATH may disagree.
    assert_eq!(node(&shape, "/unknown").type_tag(), None);
    assert_eq!(node(&shape, "/wrong").access(), Some(5));
    let (name, mismatch) = shape
        .root
        .contents()
        .unwrap()
        .iter()
        .find(|(_, n)| n.full_path() == Some("/different"))
        .unwrap();
    assert_eq!(name, "mismatch");
    assert_eq!(mismatch.type_tag(), Some("i"));

    let triggers = tree_of("events-and-triggers");
    let tags: Vec<_> = triggers
        .root
        .walk()
        .filter_map(SourceNode::type_tag)
        .collect();
    assert!(
        ["", "I", "N"].iter().all(|t| tags.contains(t)),
        "bare, I and N are three forms: {tags:?}"
    );

    let unsupported = tree_of("unsupported-forms");
    assert!(
        unsupported.root.walk().any(|n| n.type_tag() == Some("E")),
        "a private tag survives"
    );

    let critical = tree_of("critical");
    assert!(critical.root.walk().any(|n| n.critical() == Some(true)));
}

#[test]
fn keeps_numbers_as_the_server_wrote_them() {
    let colour = tree_of("spec-colour");
    let text = colour.to_json().to_json_string();
    assert!(
        text.contains("0.980392156862745,0.392156862745098,0.196078431372549"),
        "{text}"
    );
    // `1.0` and `1` stay apart: the mapping decides what each means.
    let tree = tree_of("spec-tree");
    let range = node(&tree, "/foo").range().unwrap().as_array().unwrap()[0].clone();
    assert_eq!(range.get("MAX").unwrap().number_text(), Some("100.0"));
    assert_eq!(range.get("MAX").unwrap().as_i64(), None);
    let bar = node(&tree, "/bar").range().unwrap().as_array().unwrap()[0].clone();
    assert_eq!(bar.get("MAX").unwrap().as_i64(), Some(50));
}

#[test]
fn keeps_endpoint_facts_unclamped_and_unresolved() {
    let invalid = host_info_of("output-invalid");
    assert_eq!(invalid.osc_ip(), Some("0.0.0.0"));
    assert_eq!(
        invalid.osc_port(),
        Some(70000),
        "the reader never repairs a port"
    );
    assert_eq!(host_info_of("output-tcp").osc_transport(), Some("TCP"));
    let udp = host_info_of("output-udp");
    assert!(udp.ws_port().is_some());
    assert_ne!(udp.osc_port(), udp.ws_port());
    assert!(
        host_info_of("critical").attributes().is_empty(),
        "a valid empty HOST_INFO"
    );
}
