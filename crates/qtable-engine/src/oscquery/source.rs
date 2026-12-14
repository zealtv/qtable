//! The typed source tree: what an OSCQuery server said, before anything is mapped onto qtable.
//!
//! Every node keeps every attribute it arrived with, as raw JSON in document order, including
//! attributes this code has never heard of. The typed accessors read the raw attributes and say
//! `None` when an attribute is absent *or* has an unexpected shape; [`SourceNode::attribute`]
//! tells the two apart. Deciding what a missing `TYPE` or an odd `ACCESS` means belongs to the
//! mapping, which needs the raw facts to report it. Nothing here rescales, infers or drops.

use std::fmt;

use super::json::{self, Json, JsonError};

/// The node attributes of the OSCQuery proposal, `HTML` included (a request selector the proposal
/// never lists in a reply, so a node carrying it holds an unknown thing worth keeping), and
/// `ARGUMENT_NAMES`, which qtable reads although the proposal doesn't have it yet (drafted for it
/// on 2026-12-09: one name per argument, built as `UNIT` is).
pub const KNOWN_ATTRIBUTES: [&str; 15] = [
    "FULL_PATH",
    "CONTENTS",
    "TYPE",
    "ACCESS",
    "VALUE",
    "RANGE",
    "DESCRIPTION",
    "TAGS",
    "EXTENDED_TYPE",
    "UNIT",
    "CLIPMODE",
    "CRITICAL",
    "OVERLOADS",
    "HTML",
    "ARGUMENT_NAMES",
];

/// One node of an OSCQuery tree: a container, a method, or both.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceNode {
    /// Every attribute but `CONTENTS` and `OVERLOADS`, as the server sent it, in document order.
    attributes: Vec<(String, Json)>,
    /// The children, as (name, node) in document order. `None` when `CONTENTS` is absent, which
    /// makes this a method; `Some` of an empty list is a container with no children.
    contents: Option<Vec<(String, SourceNode)>>,
    /// Alternate method descriptions at this address, in document order. `None` when `OVERLOADS`
    /// is absent.
    overloads: Option<Vec<SourceNode>>,
}

impl SourceNode {
    /// The raw value of attribute `name` (not `CONTENTS` or `OVERLOADS`, which are structure).
    pub fn attribute(&self, name: &str) -> Option<&Json> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// All attributes but `CONTENTS` and `OVERLOADS`, raw, in document order.
    pub fn attributes(&self) -> &[(String, Json)] {
        &self.attributes
    }

    /// The attributes this code does not know, raw, in document order: vendor extensions and
    /// anything a later proposal adds.
    pub fn unknown_attributes(&self) -> impl Iterator<Item = &(String, Json)> {
        self.attributes
            .iter()
            .filter(|(key, _)| !KNOWN_ATTRIBUTES.contains(&key.as_str()))
    }

    /// The children of a container, in document order. `None` for a node without `CONTENTS`.
    pub fn contents(&self) -> Option<&[(String, SourceNode)]> {
        self.contents.as_deref()
    }

    /// The alternate method descriptions, in document order. `None` without `OVERLOADS`.
    pub fn overloads(&self) -> Option<&[SourceNode]> {
        self.overloads.as_deref()
    }

    /// `FULL_PATH`, when it is a string.
    pub fn full_path(&self) -> Option<&str> {
        self.attribute("FULL_PATH")?.as_str()
    }

    /// `TYPE`, the OSC typetag string, when it is a string. `Some("")` is an explicit empty tag.
    pub fn type_tag(&self) -> Option<&str> {
        self.attribute("TYPE")?.as_str()
    }

    /// `ACCESS`, when it is a plain integer: 0 none, 1 read, 2 write, 3 both.
    pub fn access(&self) -> Option<i64> {
        self.attribute("ACCESS")?.as_i64()
    }

    /// `DESCRIPTION`, when it is a string.
    pub fn description(&self) -> Option<&str> {
        self.attribute("DESCRIPTION")?.as_str()
    }

    /// `CRITICAL`, when it is a boolean.
    pub fn critical(&self) -> Option<bool> {
        self.attribute("CRITICAL")?.as_bool()
    }

    /// `VALUE`, raw: its shape follows `TYPE`, and `{}` means no value yet.
    pub fn value(&self) -> Option<&Json> {
        self.attribute("VALUE")
    }

    /// `RANGE`, raw: per-value objects of `MIN`, `MAX` and `VALS`, or the scalar shorthand.
    pub fn range(&self) -> Option<&Json> {
        self.attribute("RANGE")
    }

    /// `TAGS`, raw.
    pub fn tags(&self) -> Option<&Json> {
        self.attribute("TAGS")
    }

    /// `EXTENDED_TYPE`, raw: per-value semantic strings.
    pub fn extended_type(&self) -> Option<&Json> {
        self.attribute("EXTENDED_TYPE")
    }

    /// `UNIT`, raw: per-value unit strings.
    pub fn unit(&self) -> Option<&Json> {
        self.attribute("UNIT")
    }

    /// `CLIPMODE`, raw: per-value `none`, `low`, `high` or `both`.
    pub fn clipmode(&self) -> Option<&Json> {
        self.attribute("CLIPMODE")
    }

    /// `ARGUMENT_NAMES`, raw: one name (or `null`) per value, with no single-value shorthand.
    pub fn argument_names(&self) -> Option<&Json> {
        self.attribute("ARGUMENT_NAMES")
    }

    /// This node and every node below it through `CONTENTS`, depth first, parents before children,
    /// children in document order. Overload descriptions are not visited: they describe their
    /// owner's address, and are reached through [`SourceNode::overloads`].
    pub fn walk(&self) -> Walk<'_> {
        Walk { stack: vec![self] }
    }

    /// The node as JSON: the attributes in document order, then `CONTENTS`, then `OVERLOADS`.
    /// Reading the text gives back an equal tree; only the position of those two keys among a
    /// node's attributes is not kept.
    pub fn to_json(&self) -> Json {
        let mut members = self.attributes.clone();
        if let Some(children) = &self.contents {
            let children = children
                .iter()
                .map(|(name, node)| (name.clone(), node.to_json()))
                .collect();
            members.push(("CONTENTS".to_string(), Json::Object(children)));
        }
        if let Some(overloads) = &self.overloads {
            let overloads = overloads.iter().map(SourceNode::to_json).collect();
            members.push(("OVERLOADS".to_string(), Json::Array(overloads)));
        }
        Json::Object(members)
    }

    fn from_json(value: Json, at: &mut Vec<String>) -> Result<SourceNode, TreeError> {
        let Json::Object(members) = value else {
            return Err(TreeError::new(at, TreeErrorKind::NotAnObject("a node")));
        };
        let mut attributes = Vec::new();
        let mut contents = None;
        let mut overloads = None;
        for (key, value) in members {
            match key.as_str() {
                "CONTENTS" => {
                    let Json::Object(children) = value else {
                        at.push("CONTENTS".to_string());
                        return Err(TreeError::new(at, TreeErrorKind::NotAnObject("CONTENTS")));
                    };
                    let mut nodes = Vec::with_capacity(children.len());
                    for (name, child) in children {
                        at.push(name);
                        let node = SourceNode::from_json(child, at)?;
                        let name = at.pop().expect("the name pushed above");
                        nodes.push((name, node));
                    }
                    contents = Some(nodes);
                }
                "OVERLOADS" => {
                    let Json::Array(forms) = value else {
                        at.push("OVERLOADS".to_string());
                        return Err(TreeError::new(at, TreeErrorKind::NotAnArray("OVERLOADS")));
                    };
                    let mut nodes = Vec::with_capacity(forms.len());
                    for (index, form) in forms.into_iter().enumerate() {
                        at.push(format!("OVERLOADS[{index}]"));
                        nodes.push(SourceNode::from_json(form, at)?);
                        at.pop();
                    }
                    overloads = Some(nodes);
                }
                _ => attributes.push((key, value)),
            }
        }
        Ok(SourceNode {
            attributes,
            contents,
            overloads,
        })
    }
}

/// Depth-first iterator over a node and its `CONTENTS` descendants.
pub struct Walk<'a> {
    stack: Vec<&'a SourceNode>,
}

impl<'a> Iterator for Walk<'a> {
    type Item = &'a SourceNode;

    fn next(&mut self) -> Option<&'a SourceNode> {
        let node = self.stack.pop()?;
        if let Some(children) = node.contents() {
            self.stack
                .extend(children.iter().rev().map(|(_, child)| child));
        }
        Some(node)
    }
}

/// An OSCQuery reply for a node request: the root node of the tree, or of a subtree.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceTree {
    pub root: SourceNode,
}

impl SourceTree {
    /// Read a tree from the JSON text of a node reply.
    pub fn parse(text: &str, max_depth: usize) -> Result<SourceTree, SourceError> {
        let value = json::parse(text, max_depth).map_err(SourceError::Json)?;
        SourceTree::from_json(value).map_err(SourceError::Tree)
    }

    /// Read a tree from already-parsed JSON, which it takes apart rather than copies.
    pub fn from_json(value: Json) -> Result<SourceTree, TreeError> {
        Ok(SourceTree {
            root: SourceNode::from_json(value, &mut Vec::new())?,
        })
    }

    /// The tree as JSON; see [`SourceNode::to_json`].
    pub fn to_json(&self) -> Json {
        self.root.to_json()
    }
}

/// The answer to `?HOST_INFO`: the server's name, its OSC and WebSocket endpoints and its
/// capabilities, every key kept raw and in document order.
#[derive(Clone, Debug, PartialEq)]
pub struct HostInfo {
    attributes: Vec<(String, Json)>,
}

impl HostInfo {
    /// Read `HOST_INFO` from the JSON text of its reply. The reply is the object itself, with no
    /// `HOST_INFO` wrapper; `{}` is a valid answer that says nothing.
    pub fn parse(text: &str, max_depth: usize) -> Result<HostInfo, SourceError> {
        let value = json::parse(text, max_depth).map_err(SourceError::Json)?;
        HostInfo::from_json(value).map_err(SourceError::Tree)
    }

    /// Read `HOST_INFO` from already-parsed JSON, which must be an object.
    pub fn from_json(value: Json) -> Result<HostInfo, TreeError> {
        match value {
            Json::Object(attributes) => Ok(HostInfo { attributes }),
            _ => Err(TreeError::new(
                &[],
                TreeErrorKind::NotAnObject("the HOST_INFO reply"),
            )),
        }
    }

    pub fn attribute(&self, name: &str) -> Option<&Json> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// Every key, raw, in document order.
    pub fn attributes(&self) -> &[(String, Json)] {
        &self.attributes
    }

    /// `NAME`, when it is a string.
    pub fn name(&self) -> Option<&str> {
        self.attribute("NAME")?.as_str()
    }

    /// `OSC_IP`, when it is a string.
    pub fn osc_ip(&self) -> Option<&str> {
        self.attribute("OSC_IP")?.as_str()
    }

    /// `OSC_PORT`, when it is a plain integer. A value outside 1–65535 comes back as is: whether
    /// it makes a usable Output is the mapping's call.
    pub fn osc_port(&self) -> Option<i64> {
        self.attribute("OSC_PORT")?.as_i64()
    }

    /// `OSC_TRANSPORT`, when it is a string (`UDP` or `TCP` in the proposal).
    pub fn osc_transport(&self) -> Option<&str> {
        self.attribute("OSC_TRANSPORT")?.as_str()
    }

    /// `WS_IP`, when it is a string.
    pub fn ws_ip(&self) -> Option<&str> {
        self.attribute("WS_IP")?.as_str()
    }

    /// `WS_PORT`, when it is a plain integer.
    pub fn ws_port(&self) -> Option<i64> {
        self.attribute("WS_PORT")?.as_i64()
    }

    /// The `EXTENSIONS` map as (capability, advertised) in document order, unknown names included.
    /// `None` when the key is absent or not an object; a capability whose value is not a boolean
    /// is left out of the list (read it raw through [`HostInfo::attribute`]).
    pub fn extensions(&self) -> Option<Vec<(&str, bool)>> {
        let members = self.attribute("EXTENSIONS")?.as_object()?;
        Some(
            members
                .iter()
                .filter_map(|(name, value)| Some((name.as_str(), value.as_bool()?)))
                .collect(),
        )
    }

    /// Whether `EXTENSIONS` advertises `name` as true; absent names are unsupported.
    pub fn supports(&self, name: &str) -> bool {
        self.attribute("EXTENSIONS")
            .and_then(|extensions| extensions.get(name))
            .and_then(Json::as_bool)
            .unwrap_or(false)
    }
}

/// Why a reply could not be read as a tree or as `HOST_INFO`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    Json(JsonError),
    Tree(TreeError),
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SourceError::Json(error) => write!(f, "not valid JSON: {error}"),
            SourceError::Tree(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SourceError {}

/// What was wrong with the shape of valid JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeErrorKind {
    /// A node, `CONTENTS` or the `HOST_INFO` reply that is not a JSON object.
    NotAnObject(&'static str),
    /// `OVERLOADS` that is not a JSON array.
    NotAnArray(&'static str),
}

/// A structural error and where it is: the node names from the root down, `CONTENTS` and
/// `OVERLOADS[i]` entries included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeError {
    pub kind: TreeErrorKind,
    pub at: Vec<String>,
}

impl TreeError {
    fn new(at: &[String], kind: TreeErrorKind) -> Self {
        TreeError {
            kind,
            at: at.to_vec(),
        }
    }
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            TreeErrorKind::NotAnObject(what) => write!(f, "{what} must be a JSON object")?,
            TreeErrorKind::NotAnArray(what) => write!(f, "{what} must be a JSON array")?,
        }
        if !self.at.is_empty() {
            write!(f, " (at /{})", self.at.join("/"))?;
        }
        Ok(())
    }
}

impl std::error::Error for TreeError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(text: &str) -> SourceTree {
        SourceTree::parse(text, 64).unwrap_or_else(|e| panic!("{e}"))
    }

    #[test]
    fn keeps_known_and_unknown_attributes_in_order() {
        let t = tree(
            r#"{"X_VENDOR":{"k":1},"FULL_PATH":"/a","TYPE":"f","ACCESS":3,"VALUE":[0.5],
                "RANGE":[{"MIN":0,"MAX":1}],"DESCRIPTION":"d","TAGS":["t"],"EXTENDED_TYPE":["x"],
                "UNIT":["u"],"CLIPMODE":["both"],"CRITICAL":true,"HTML":"h","later":null}"#,
        );
        let node = &t.root;
        let names: Vec<_> = node.attributes().iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(
            names,
            [
                "X_VENDOR",
                "FULL_PATH",
                "TYPE",
                "ACCESS",
                "VALUE",
                "RANGE",
                "DESCRIPTION",
                "TAGS",
                "EXTENDED_TYPE",
                "UNIT",
                "CLIPMODE",
                "CRITICAL",
                "HTML",
                "later"
            ]
        );
        let unknown: Vec<_> = node.unknown_attributes().map(|(k, _)| k.as_str()).collect();
        assert_eq!(unknown, ["X_VENDOR", "later"]);
        assert_eq!(node.full_path(), Some("/a"));
        assert_eq!(node.type_tag(), Some("f"));
        assert_eq!(node.access(), Some(3));
        assert_eq!(node.description(), Some("d"));
        assert_eq!(node.critical(), Some(true));
        assert_eq!(node.value().unwrap().to_json_string(), "[0.5]");
        assert_eq!(
            node.range().unwrap().to_json_string(),
            r#"[{"MIN":0,"MAX":1}]"#
        );
        assert_eq!(node.tags().unwrap().to_json_string(), r#"["t"]"#);
        assert_eq!(node.extended_type().unwrap().to_json_string(), r#"["x"]"#);
        assert_eq!(node.unit().unwrap().to_json_string(), r#"["u"]"#);
        assert_eq!(node.clipmode().unwrap().to_json_string(), r#"["both"]"#);
    }

    #[test]
    fn a_wrongly_shaped_attribute_is_kept_raw_and_reads_as_none() {
        let t =
            tree(r#"{"FULL_PATH":5,"TYPE":["f"],"ACCESS":"3","CRITICAL":1,"DESCRIPTION":null}"#);
        assert_eq!(t.root.full_path(), None);
        assert_eq!(t.root.type_tag(), None);
        assert_eq!(t.root.access(), None);
        assert_eq!(t.root.critical(), None);
        assert_eq!(t.root.description(), None);
        assert_eq!(
            t.root.attribute("FULL_PATH"),
            Some(&Json::Number("5".into()))
        );
        assert_eq!(t.root.attribute("DESCRIPTION"), Some(&Json::Null));
        assert_eq!(t.root.attribute("TAGS"), None);
    }

    #[test]
    fn an_empty_type_is_not_a_missing_type() {
        let t = tree(r#"{"CONTENTS":{"bare":{"TYPE":""},"none":{}}}"#);
        let children = t.root.contents().unwrap();
        assert_eq!(children[0].1.type_tag(), Some(""));
        assert_eq!(children[1].1.type_tag(), None);
        assert_eq!(children[1].1.attribute("TYPE"), None);
    }

    #[test]
    fn contents_keep_order_and_walk_is_depth_first() {
        let t = tree(
            r#"{"FULL_PATH":"/","CONTENTS":{
                "z":{"FULL_PATH":"/z","CONTENTS":{"y":{"FULL_PATH":"/z/y"}}},
                "a":{"FULL_PATH":"/a"}}}"#,
        );
        let paths: Vec<_> = t.root.walk().map(|n| n.full_path().unwrap()).collect();
        assert_eq!(paths, ["/", "/z", "/z/y", "/a"]);
        let empty = tree(r#"{"CONTENTS":{}}"#);
        assert_eq!(empty.root.contents().map(<[_]>::len), Some(0));
        assert_eq!(tree("{}").root.contents(), None);
    }

    #[test]
    fn a_node_with_a_type_keeps_its_children_too() {
        let t = tree(r#"{"TYPE":"f","CONTENTS":{"c":{"TYPE":"i"}}}"#);
        assert_eq!(t.root.type_tag(), Some("f"));
        assert_eq!(t.root.contents().unwrap()[0].1.type_tag(), Some("i"));
    }

    #[test]
    fn overloads_are_kept_apart_from_children() {
        let t = tree(
            r#"{"FULL_PATH":"/a","TYPE":"f","OVERLOADS":[{"TYPE":"ff","ACCESS":2,"n":1},{"TYPE":""}]}"#,
        );
        let overloads = t.root.overloads().unwrap();
        assert_eq!(overloads.len(), 2);
        assert_eq!(overloads[0].type_tag(), Some("ff"));
        assert_eq!(overloads[0].attribute("n").unwrap().as_i64(), Some(1));
        assert_eq!(overloads[1].type_tag(), Some(""));
        assert_eq!(t.root.walk().count(), 1);
    }

    #[test]
    fn refuses_a_structure_it_cannot_walk() {
        let at = |text: &str| match SourceTree::parse(text, 64).unwrap_err() {
            SourceError::Tree(e) => (e.kind, e.at),
            other => panic!("{other}"),
        };
        assert_eq!(at("[]"), (TreeErrorKind::NotAnObject("a node"), vec![]));
        assert_eq!(at("5"), (TreeErrorKind::NotAnObject("a node"), vec![]));
        assert_eq!(
            at(r#"{"CONTENTS":[]}"#),
            (
                TreeErrorKind::NotAnObject("CONTENTS"),
                vec!["CONTENTS".into()]
            )
        );
        assert_eq!(
            at(r#"{"CONTENTS":{"a":{"CONTENTS":{"b":null}}}}"#),
            (
                TreeErrorKind::NotAnObject("a node"),
                vec!["a".into(), "b".into()]
            )
        );
        assert_eq!(
            at(r#"{"OVERLOADS":{}}"#),
            (
                TreeErrorKind::NotAnArray("OVERLOADS"),
                vec!["OVERLOADS".into()]
            )
        );
        assert_eq!(
            at(r#"{"OVERLOADS":[{},"x"]}"#),
            (
                TreeErrorKind::NotAnObject("a node"),
                vec!["OVERLOADS[1]".into()]
            )
        );
        let message = SourceTree::parse(r#"{"CONTENTS":{"a":3}}"#, 64)
            .unwrap_err()
            .to_string();
        assert_eq!(message, "a node must be a JSON object (at /a)");
    }

    #[test]
    fn json_failures_pass_through_with_their_position() {
        let error = SourceTree::parse(r#"{"CONTENTS":{"a":1,}}"#, 64).unwrap_err();
        assert!(matches!(error, SourceError::Json(_)));
        assert!(
            error
                .to_string()
                .starts_with("not valid JSON: a trailing comma")
        );
    }

    #[test]
    fn large_integers_survive_in_values_and_ranges() {
        let t = tree(
            r#"{"TYPE":"h","VALUE":[9223372036854775807],"RANGE":[{"MIN":-9223372036854775808,"MAX":18446744073709551615}]}"#,
        );
        assert_eq!(
            t.root.value().unwrap().to_json_string(),
            "[9223372036854775807]"
        );
        let range = &t.root.range().unwrap().as_array().unwrap()[0];
        assert_eq!(range.get("MIN").unwrap().as_i64(), Some(i64::MIN));
        assert_eq!(range.get("MAX").unwrap().as_u64(), Some(u64::MAX));
    }

    #[test]
    fn writes_a_tree_that_reads_back_equal() {
        let t = tree(
            r#"{"X":1,"FULL_PATH":"/","OVERLOADS":[{"TYPE":"i"}],"CONTENTS":{"b":{"TYPE":"f","VALUE":[1.0]},"a":{}}}"#,
        );
        let text = t.to_json().to_json_string();
        assert_eq!(SourceTree::parse(&text, 64).unwrap(), t);
    }

    #[test]
    fn host_info_keeps_every_key() {
        let h = HostInfo::parse(
            r#"{"NAME":"n","OSC_IP":"10.0.0.2","OSC_PORT":9001,"OSC_TRANSPORT":"UDP","WS_IP":"10.0.0.3",
                "WS_PORT":9002,"EXTENSIONS":{"ACCESS":true,"LISTEN":false,"X":true,"odd":1},"future":[1]}"#,
            64,
        )
        .unwrap();
        assert_eq!(h.name(), Some("n"));
        assert_eq!(h.osc_ip(), Some("10.0.0.2"));
        assert_eq!(h.osc_port(), Some(9001));
        assert_eq!(h.osc_transport(), Some("UDP"));
        assert_eq!(h.ws_ip(), Some("10.0.0.3"));
        assert_eq!(h.ws_port(), Some(9002));
        assert_eq!(
            h.extensions(),
            Some(vec![("ACCESS", true), ("LISTEN", false), ("X", true)])
        );
        assert!(h.supports("ACCESS") && !h.supports("LISTEN") && !h.supports("RANGE"));
        assert_eq!(h.attribute("future").unwrap().to_json_string(), "[1]");
        assert_eq!(h.attributes().len(), 8);
    }

    #[test]
    fn host_info_out_of_range_port_comes_back_unclamped() {
        let h = HostInfo::parse(r#"{"OSC_PORT":70000,"WS_PORT":"9"}"#, 64).unwrap();
        assert_eq!(h.osc_port(), Some(70000));
        assert_eq!(h.ws_port(), None);
        assert_eq!(h.attribute("WS_PORT").unwrap().as_str(), Some("9"));
    }

    #[test]
    fn an_empty_host_info_is_valid_and_a_non_object_is_not() {
        let h = HostInfo::parse("{}", 64).unwrap();
        assert!(h.attributes().is_empty());
        assert_eq!(h.name(), None);
        assert_eq!(h.extensions(), None);
        for text in ["[]", "null", "\"x\"", "3"] {
            assert!(matches!(
                HostInfo::parse(text, 64).unwrap_err(),
                SourceError::Tree(_)
            ));
        }
        assert!(matches!(
            HostInfo::parse("{\"NAME\":}", 64).unwrap_err(),
            SourceError::Json(_)
        ));
    }
}
