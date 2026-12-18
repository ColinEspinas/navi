//! A page as an agent reads it: the accessibility tree Chromium computes
//! for it (`Accessibility.getFullAXTree`), written as compact text, each
//! element the agent can act on numbered in brackets.
//!
//! The numbers are refs: ref `n` is the `n`th element numbered, kept as the
//! DOM node Chromium names it by (its `backendDOMNodeId`), which the tools
//! that act find it again by. They hold until the page is read again.

use serde_json::Value;
use std::{collections::HashMap, fmt::Write as _};

/// The most text a page is written as, in characters: what is past it is
/// read by scrolling, or found.
pub const TEXT_AT_MOST: usize = 40_000;
/// The longest name or value of an element written.
const NAME_AT_MOST: usize = 160;
/// The most options of a list written.
const OPTIONS_AT_MOST: usize = 25;
/// How deep the tree is followed.
const DEPTH_AT_MOST: usize = 400;

/// A page read.
#[derive(Debug, Default, PartialEq)]
pub struct Snapshot {
    pub text: String,
    /// The DOM node of each ref, ref 1 first.
    pub refs: Vec<i64>,
    /// The page has more than was written.
    pub cut: bool,
}

/// What can be acted on, by role.
fn is_interactive(role: &str) -> bool {
    matches!(
        role,
        "link"
            | "button"
            | "textbox"
            | "searchbox"
            | "combobox"
            | "listbox"
            | "checkbox"
            | "radio"
            | "switch"
            | "slider"
            | "spinbutton"
            | "tab"
            | "menuitem"
            | "menuitemcheckbox"
            | "menuitemradio"
            | "treeitem"
            | "option"
            | "PopUpButton"
            | "ToggleButton"
            | "DisclosureTriangle"
    )
}

/// What starts a line of its own, and ends it.
fn is_block(role: &str) -> bool {
    matches!(
        role,
        "paragraph"
            | "heading"
            | "listitem"
            | "list"
            | "row"
            | "table"
            | "blockquote"
            | "article"
            | "section"
            | "main"
            | "navigation"
            | "banner"
            | "contentinfo"
            | "complementary"
            | "region"
            | "form"
            | "dialog"
            | "alert"
            | "figure"
            | "Pre"
            | "code"
            | "DescriptionList"
            | "term"
            | "definition"
            | "separator"
            | "group"
            | "toolbar"
            | "tablist"
            | "tabpanel"
            | "menu"
            | "menubar"
            | "Iframe"
            | "RootWebArea"
            | "WebArea"
    )
}

fn is_cell(role: &str) -> bool {
    matches!(role, "cell" | "gridcell" | "columnheader" | "rowheader")
}

/// A value the tree gives as `{ "type": ..., "value": ... }`, as text.
fn text_of(value: Option<&Value>) -> Option<String> {
    let value = value?.get("value")?;
    let text = match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => return None,
    };
    let text = collapse(&text);
    (!text.is_empty()).then_some(text)
}

/// `text` with its runs of white space as one space, trimmed.
fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn shorten(text: &str, at_most: usize) -> String {
    if text.chars().count() <= at_most {
        return text.to_string();
    }
    let mut short: String = text.chars().take(at_most).collect();
    short.push('…');
    short
}

/// A node of the tree.
struct Node<'a>(&'a Value);

impl<'a> Node<'a> {
    fn role(&self) -> &'a str {
        self.0
            .get("role")
            .and_then(|role| role.get("value"))
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    fn ignored(&self) -> bool {
        self.0
            .get("ignored")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    fn name(&self) -> Option<String> {
        text_of(self.0.get("name"))
    }

    /// What the element holds. A password's dots are not told, nor how
    /// many there are.
    fn value(&self) -> Option<String> {
        let value = text_of(self.0.get("value"))?;
        Some(if value.chars().all(|c| matches!(c, '•' | '●')) {
            "(hidden)".to_string()
        } else {
            value
        })
    }

    fn dom_node(&self) -> Option<i64> {
        self.0.get("backendDOMNodeId").and_then(Value::as_i64)
    }

    fn children(&self) -> impl Iterator<Item = &'a str> {
        self.0
            .get("childIds")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
    }

    /// A property of the node, as text.
    fn property(&self, name: &str) -> Option<String> {
        self.0
            .get("properties")?
            .as_array()?
            .iter()
            .find(|property| property.get("name").and_then(Value::as_str) == Some(name))
            .and_then(|property| text_of(property.get("value")))
    }

    fn is(&self, name: &str) -> bool {
        self.property(name).as_deref() == Some("true")
    }
}

struct Writer<'a> {
    nodes: HashMap<&'a str, &'a Value>,
    text: String,
    /// What is said on the line being written, piece by piece.
    line: Vec<String>,
    /// What the line starts with: the mark of a list's item.
    prefix: Option<&'static str>,
    refs: Vec<i64>,
    cut: bool,
}

impl<'a> Writer<'a> {
    fn flush(&mut self) {
        let line = self.line.join(" ");
        self.line.clear();
        let prefix = self.prefix.take();
        let line = line.trim();
        if line.is_empty() || self.cut {
            return;
        }
        if self.text.len() + line.len() > TEXT_AT_MOST {
            self.cut = true;
            return;
        }
        if let Some(prefix) = prefix {
            self.text.push_str(prefix);
        }
        self.text.push_str(line);
        self.text.push('\n');
    }

    fn say(&mut self, piece: String) {
        if !piece.is_empty() {
            self.line.push(piece);
        }
    }

    /// Writes `id` and what is under it.
    fn walk(&mut self, id: &str, depth: usize) {
        if self.cut || depth > DEPTH_AT_MOST {
            return;
        }
        let Some(node) = self.nodes.get(id).copied().map(Node) else {
            return;
        };
        let role = node.role();
        if node.ignored() || role == "none" || role == "generic" || role.is_empty() {
            return self.walk_children(&node, depth);
        }
        match role {
            "StaticText" => {
                if let Some(text) = node.name() {
                    self.say(text);
                }
            }
            "InlineTextBox" => {}
            "LineBreak" => self.flush(),
            "image" | "img" | "graphics-document" => {
                if let Some(name) = node.name() {
                    self.say(format!("(image: {})", shorten(&name, NAME_AT_MOST)));
                }
            }
            "heading" => {
                self.flush();
                let level = node
                    .property("level")
                    .and_then(|level| level.parse::<usize>().ok())
                    .unwrap_or(2)
                    .clamp(1, 6);
                if let Some(name) = node.name() {
                    self.say(format!(
                        "{} {}",
                        "#".repeat(level),
                        shorten(&name, NAME_AT_MOST)
                    ));
                    self.flush();
                    // What can be acted on in it, a link most often.
                    self.walk_interactive(&node, depth);
                } else {
                    self.walk_children(&node, depth);
                }
                self.flush();
            }
            role if is_interactive(role) => self.element(&node, role, depth),
            "listitem" => {
                self.flush();
                self.prefix = Some("- ");
                self.walk_children(&node, depth);
                self.flush();
            }
            role if is_cell(role) => {
                self.walk_children(&node, depth);
                self.say("|".to_string());
            }
            role if is_block(role) => {
                self.flush();
                self.walk_children(&node, depth);
                self.flush();
            }
            _ => self.walk_children(&node, depth),
        }
    }

    fn walk_children(&mut self, node: &Node<'a>, depth: usize) {
        for child in node.children() {
            self.walk(child, depth + 1);
        }
    }

    /// Writes what can be acted on under `node`, and nothing else.
    fn walk_interactive(&mut self, node: &Node<'a>, depth: usize) {
        if depth > DEPTH_AT_MOST {
            return;
        }
        for child in node.children() {
            let Some(child) = self.nodes.get(child).copied().map(Node) else {
                continue;
            };
            let role = child.role();
            if !child.ignored() && is_interactive(role) {
                self.flush();
                self.element(&child, role, depth + 1);
            } else {
                self.walk_interactive(&child, depth + 1);
            }
        }
    }

    /// Writes an element that can be acted on, numbered when it can be
    /// found again, on a line of its own.
    fn element(&mut self, node: &Node<'a>, role: &str, depth: usize) {
        self.flush();
        let mut said = String::new();
        if let Some(dom_node) = node.dom_node() {
            self.refs.push(dom_node);
            let _ = write!(said, "[{}] ", self.refs.len());
        }
        said.push_str(role);
        let name = node.name();
        if let Some(name) = &name {
            let _ = write!(said, " \"{}\"", shorten(name, NAME_AT_MOST));
        }
        let mut options = Vec::new();
        if matches!(role, "combobox" | "listbox" | "PopUpButton") {
            self.options_of(node, &mut options, depth);
        }
        if let Some(value) = node.value().filter(|value| Some(value) != name.as_ref()) {
            let _ = write!(said, " = \"{}\"", shorten(&value, NAME_AT_MOST));
        }
        for (property, shown) in [
            ("focused", "focused"),
            ("disabled", "disabled"),
            ("required", "required"),
            ("selected", "selected"),
            ("pressed", "pressed"),
        ] {
            if node.is(property) {
                let _ = write!(said, " ({shown})");
            }
        }
        match node.property("checked").as_deref() {
            Some("true") => said.push_str(" (checked)"),
            Some("mixed") => said.push_str(" (mixed)"),
            Some("false") => said.push_str(" (not checked)"),
            _ => {}
        }
        match node.property("expanded").as_deref() {
            Some("true") => said.push_str(" (expanded)"),
            Some("false") => said.push_str(" (collapsed)"),
            _ => {}
        }
        if role == "link"
            && let Some(url) = node.property("url")
        {
            let _ = write!(said, " -> {}", shorten(&url, NAME_AT_MOST * 2));
        }
        if !options.is_empty() {
            let more = options.len().saturating_sub(OPTIONS_AT_MOST);
            options.truncate(OPTIONS_AT_MOST);
            let _ = write!(said, " options: {}", options.join(", "));
            if more > 0 {
                let _ = write!(said, " and {more} more");
            }
        }
        self.say(said);
        self.flush();
        // A group of choices, a menu: what is in it is written after it.
        if matches!(role, "tab" | "treeitem" | "menuitem") {
            self.walk_interactive(node, depth);
        }
    }

    /// The options under a list, each as it is written: its name, quoted,
    /// and whether it is chosen.
    fn options_of(&self, node: &Node<'a>, options: &mut Vec<String>, depth: usize) {
        if depth > DEPTH_AT_MOST {
            return;
        }
        for child in node.children() {
            let Some(child) = self.nodes.get(child).copied().map(Node) else {
                continue;
            };
            if matches!(child.role(), "option" | "MenuListOption") {
                if let Some(name) = child.name() {
                    let chosen = if child.is("selected") {
                        " (selected)"
                    } else {
                        ""
                    };
                    options.push(format!("\"{}\"{chosen}", shorten(&name, 60)));
                }
            } else {
                self.options_of(&child, options, depth + 1);
            }
        }
    }
}

/// Writes the tree Chromium answered `Accessibility.getFullAXTree` with.
pub fn write(tree: &Value) -> Snapshot {
    let nodes: Vec<&Value> = tree
        .get("nodes")
        .and_then(Value::as_array)
        .map(|nodes| nodes.iter().collect())
        .unwrap_or_default();
    let by_id: HashMap<&str, &Value> = nodes
        .iter()
        .filter_map(|node| Some((node.get("nodeId")?.as_str()?, *node)))
        .collect();
    // The root has no parent; the first node is it as Chromium lists them.
    let root = nodes
        .iter()
        .find(|node| node.get("parentId").is_none())
        .or(nodes.first())
        .and_then(|node| node.get("nodeId")?.as_str());
    let mut writer = Writer {
        nodes: by_id,
        text: String::new(),
        line: Vec::new(),
        prefix: None,
        refs: Vec::new(),
        cut: false,
    };
    if let Some(root) = root {
        writer.walk(root, 0);
        writer.flush();
    }
    Snapshot {
        text: writer.text,
        refs: writer.refs,
        cut: writer.cut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A node of a tree as Chromium writes it.
    fn node(id: &str, role: &str, name: &str, children: &[&str], dom: Option<i64>) -> Value {
        let mut node = json!({
            "nodeId": id,
            "ignored": false,
            "role": { "type": "role", "value": role },
            "childIds": children,
        });
        if !name.is_empty() {
            node["name"] = json!({ "type": "computedString", "value": name });
        }
        if let Some(dom) = dom {
            node["backendDOMNodeId"] = json!(dom);
        }
        node
    }

    fn with(mut node: Value, key: &str, value: Value) -> Value {
        node[key] = value;
        node
    }

    fn property(name: &str, value: Value) -> Value {
        json!({ "name": name, "value": { "type": "booleanOrUndefined", "value": value } })
    }

    fn page() -> Value {
        let mut root = node(
            "1",
            "RootWebArea",
            "Shop",
            &["2", "3", "6", "9", "13"],
            Some(1),
        );
        root["parentId"] = Value::Null;
        root.as_object_mut().expect("object").remove("parentId");
        let heading = with(
            node("2", "heading", "Welcome", &["20"], Some(2)),
            "properties",
            json!([{ "name": "level", "value": { "type": "integer", "value": 1 } }]),
        );
        let parent = |mut node: Value, parent: &str| {
            node["parentId"] = json!(parent);
            node
        };
        json!({
            "nodes": [
                root,
                parent(heading, "1"),
                parent(node("20", "StaticText", "Welcome", &[], Some(20)), "2"),
                parent(node("3", "paragraph", "", &["4", "5"], Some(3)), "1"),
                parent(node("4", "StaticText", "Prices   are", &[], Some(4)), "3"),
                parent(
                    with(
                        node("5", "link", "low", &["50"], Some(5)),
                        "properties",
                        json!([{ "name": "url", "value": { "type": "string", "value": "https://shop.example/low" } }]),
                    ),
                    "3",
                ),
                parent(node("50", "StaticText", "low", &[], Some(50)), "5"),
                parent(
                    with(
                        node("6", "textbox", "Email", &[], Some(6)),
                        "value",
                        json!({ "type": "string", "value": "a@b.c" }),
                    ),
                    "1",
                ),
                parent(node("9", "combobox", "Size", &["10"], Some(9)), "1"),
                parent(node("10", "MenuListPopup", "", &["11", "12"], None), "9"),
                parent(
                    with(
                        node("11", "MenuListOption", "Small", &[], Some(11)),
                        "properties",
                        json!([property("selected", json!(true))]),
                    ),
                    "10",
                ),
                parent(node("12", "MenuListOption", "Large", &[], Some(12)), "10"),
                parent(
                    with(
                        with(node("13", "checkbox", "Gift", &[], Some(13)), "ignored", json!(false)),
                        "properties",
                        json!([{ "name": "checked", "value": { "type": "tristate", "value": "true" } }]),
                    ),
                    "1",
                ),
            ]
        })
    }

    #[test]
    fn a_page_is_written_with_its_elements_numbered() {
        let snapshot = write(&page());
        assert_eq!(
            snapshot.text,
            "# Welcome\n\
             Prices are\n\
             [1] link \"low\" -> https://shop.example/low\n\
             [2] textbox \"Email\" = \"a@b.c\"\n\
             [3] combobox \"Size\" options: \"Small\" (selected), \"Large\"\n\
             [4] checkbox \"Gift\" (checked)\n"
        );
        assert_eq!(snapshot.refs, vec![5, 6, 9, 13]);
        assert!(!snapshot.cut);
    }

    #[test]
    fn a_password_is_read_without_its_length() {
        let tree = json!({ "nodes": [
            node("1", "RootWebArea", "", &["2"], None),
            with(
                node("2", "textbox", "Password", &[], Some(7)),
                "value",
                json!({ "type": "string", "value": "•••••••••••" }),
            ),
        ]});
        assert_eq!(
            write(&tree).text,
            "[1] textbox \"Password\" = \"(hidden)\"\n"
        );
    }

    #[test]
    fn what_is_ignored_is_passed_through_to_its_children() {
        let mut tree = page();
        let nodes = tree["nodes"].as_array_mut().expect("nodes");
        nodes[3]["ignored"] = json!(true);
        let snapshot = write(&tree);
        assert!(snapshot.text.contains("Prices are"), "{}", snapshot.text);
    }

    #[test]
    fn a_long_page_is_cut_and_says_so() {
        let text = "word ".repeat(100);
        let mut nodes = vec![node("r", "RootWebArea", "", &[], None)];
        let mut children = Vec::new();
        for at in 0..1000 {
            let paragraph = format!("p{at}");
            let words = format!("t{at}");
            nodes.push(node(&paragraph, "paragraph", "", &[words.as_str()], None));
            nodes.push(node(&words, "StaticText", &text, &[], None));
            children.push(paragraph);
        }
        nodes[0]["childIds"] = json!(children);
        let snapshot = write(&json!({ "nodes": nodes }));
        assert!(snapshot.cut);
        assert!(snapshot.text.len() <= TEXT_AT_MOST);
    }

    #[test]
    fn nothing_is_written_of_an_empty_tree() {
        assert_eq!(write(&json!({})), Snapshot::default());
    }
}
