//! The tree a view describes itself with, as the browser draws it.
//!
//! Each part is one of fndn's components, named for what it is: the browser
//! chooses the colours and the sizes. A function of the script, such as what
//! a click runs, is in the tree as the number of a [`Handler`]: the
//! functions themselves stay in the view's runtime.

use serde::Deserialize;

/// A part of a view.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Node {
    /// Parts one under the other.
    Stack { gap: Gap, children: Vec<Node> },
    /// Parts side by side, in the middle of the row's height.
    Row {
        gap: Gap,
        justify: Justify,
        children: Vec<Node>,
    },
    /// A line of text.
    Text {
        text: String,
        tone: Tone,
        size: TextSize,
        weight: Weight,
    },
    /// A row of the sidebar, as a tab's.
    #[serde(rename_all = "camelCase")]
    Item {
        icon: Option<String>,
        label: String,
        detail: Option<Detail>,
        active: bool,
        on_click: Option<Handler>,
    },
    /// A button.
    #[serde(rename_all = "camelCase")]
    Button {
        label: Option<String>,
        icon: Option<String>,
        variant: ButtonVariant,
        size: ButtonSize,
        on_click: Option<Handler>,
    },
    /// A switch, with what it turns on and off beside it.
    #[serde(rename_all = "camelCase")]
    Switch {
        label: String,
        on: bool,
        on_change: Option<Handler>,
    },
    /// One of fndn's icons, by its name.
    Icon { name: String },
    /// Keys to press.
    Kbd { keys: String },
    /// A number, as a badge.
    Count { value: i64 },
    /// A hairline between parts.
    Divider,
    /// How far something has come, from 0 to 1, or under way with no end
    /// known.
    Progress { value: Option<f32> },
    /// What shows where there is nothing to show.
    Empty {
        title: String,
        hint: Option<String>,
        icon: Option<String>,
    },
    /// A field of one line of text. What is typed is the field's, the
    /// browser's: the script is told of it, and gives `value` back.
    #[serde(rename_all = "camelCase")]
    Input {
        /// Which field it is, from one drawing to the next.
        key: String,
        value: String,
        placeholder: Option<String>,
        icon: Option<String>,
        on_input: Option<Handler>,
        on_submit: Option<Handler>,
    },
    /// A choice of one among a few options, which drop from it.
    #[serde(rename_all = "camelCase")]
    Select {
        options: Vec<String>,
        /// The position of the option chosen, if one is.
        selected: Option<u32>,
        placeholder: Option<String>,
        on_change: Option<Handler>,
    },
    /// A button that opens a menu of actions: its children are
    /// [`Node::MenuItem`]s and [`Node::Divider`]s.
    Menu {
        label: Option<String>,
        icon: Option<String>,
        variant: ButtonVariant,
        size: ButtonSize,
        children: Vec<Node>,
    },
    /// One action of a menu.
    #[serde(rename_all = "camelCase")]
    MenuItem {
        label: String,
        icon: Option<String>,
        disabled: bool,
        danger: bool,
        on_select: Option<Handler>,
    },
    /// A few words shown while the pointer is on the one part it holds.
    Tooltip { text: String, children: Vec<Node> },
    /// A small label: a category, a state.
    Tag {
        label: String,
        tone: TagTone,
        variant: TagVariant,
        icon: Option<String>,
    },
    /// A small ring that shows how far something has come, with a few
    /// characters in its middle.
    Ring {
        value: f32,
        tone: RingTone,
        label: Option<String>,
    },
    /// A long list, of which only the rows in view are drawn: its children
    /// are the rows from `first` on, as many as the script drew.
    List {
        /// Which list it is, from one drawing to the next.
        key: String,
        /// How many rows there are in all.
        count: u32,
        /// How many rows show at once.
        rows: u8,
        /// The row the first child is.
        first: u32,
        children: Vec<Node>,
    },
}

impl Node {
    /// The parts it holds, for a layout.
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Stack { children, .. }
            | Node::Row { children, .. }
            | Node::Tooltip { children, .. }
            | Node::List { children, .. } => children,
            _ => &[],
        }
    }
}

/// The space between the parts of a layout, as a step of fndn's scale of
/// space: 0 is none, 1 is the smallest, 4 the largest a view takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "u8")]
pub struct Gap(u8);

impl Gap {
    /// No space at all.
    pub const NONE: Gap = Gap(0);

    pub fn step(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for Gap {
    type Error = String;

    fn try_from(step: u8) -> Result<Self, String> {
        if step <= 4 {
            Ok(Self(step))
        } else {
            Err(format!("a gap is a step from 0 to 4, not {step}"))
        }
    }
}

/// Where the parts of a row stand in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Justify {
    /// At its start.
    Start,
    /// The first at its start, the last at its end, the others between.
    Between,
    /// At its end.
    End,
}

/// The ink of a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tone {
    /// The first ink, of what is read first.
    Default,
    /// The second ink, of what is read after.
    Muted,
    /// The third ink, of what is barely there.
    Faint,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TextSize {
    /// The size of the sidebar's rows.
    Sm,
    /// One step smaller.
    Xs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Weight {
    Regular,
    Medium,
}

/// What follows the label of an item.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Detail {
    /// A number, as a badge.
    Count(i64),
    /// A few words, quieter than the label.
    Text(String),
}

/// The buttons a view may have: none of them filled, which is for the
/// browser's own call to action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonVariant {
    Outline,
    Ghost,
    /// The quiet grey one.
    Secondary,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ButtonSize {
    /// 24 pixels high.
    Xs,
    /// 28 pixels high, as the sidebar's rows.
    Sm,
}

/// The hue of a tag: fndn's tag hues, the accent, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TagTone {
    Neutral,
    Accent,
    Blue,
    Green,
    Orange,
    Red,
    Purple,
    Cyan,
    Yellow,
    Pink,
}

/// How a tag wears its hue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum TagVariant {
    /// The box takes the hue.
    Tint,
    /// A neutral box, the hue in a dot before the label.
    Outline,
}

/// The colour of a ring's arc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RingTone {
    /// Under way.
    Orange,
    /// Done.
    Green,
    /// Gone wrong.
    Red,
    Accent,
}

/// The most rows a list shows at once.
pub const MOST_ROWS_SHOWN: u8 = 20;
/// The most rows a list has.
pub const MOST_ROWS: u32 = 100_000;
/// The most options a select has.
pub const MOST_OPTIONS: usize = 100;
/// The longest a field's text is: what is typed past it is not taken.
pub const LONGEST_INPUT: usize = 4096;

/// A function of the script that the tree last drawn calls, by its number:
/// what a click on a part runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Handler(pub(crate) u32);

/// What the user did to a part of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// An item, a button or an action of a menu was clicked.
    Click(Handler),
    /// A switch was flipped: what it should become.
    Switch(Handler, bool),
    /// The text of a field changed, or was submitted with Enter: what it
    /// is now.
    Text(Handler, String),
    /// An option of a select was chosen: its position.
    Choose(Handler, u32),
}

impl Event {
    pub(crate) fn handler(&self) -> Handler {
        match self {
            Event::Click(handler)
            | Event::Switch(handler, _)
            | Event::Text(handler, _)
            | Event::Choose(handler, _) => *handler,
        }
    }
}

/// Reads a tree from what the script returned, as data: `None` for a view
/// that shows nothing. What its parts hold is checked as well as their
/// kinds: the browser does not trust the module that made them.
pub(crate) fn read(json: &str) -> Result<Option<Node>, String> {
    let tree: Option<Node> = serde_json::from_str(json)
        .map_err(|error| format!("the view drew something unknown: {error}"))?;
    if let Some(tree) = &tree {
        check(tree)?;
    }
    Ok(tree)
}

/// Whether a part holds what it may.
fn check(node: &Node) -> Result<(), String> {
    match node {
        // The actions of a menu are read with it, and nowhere else.
        Node::MenuItem { .. } => {
            return Err("an action of a menu is drawn in a menu only".into());
        }
        Node::Menu { children, .. } => {
            if children.is_empty() {
                return Err("a menu has at least one action".into());
            }
            for child in children {
                if !matches!(child, Node::MenuItem { .. } | Node::Divider) {
                    return Err("a menu holds actions and dividers only".into());
                }
            }
            return Ok(());
        }
        Node::Tooltip { children, .. } if children.len() != 1 => {
            return Err("a tooltip holds one part".into());
        }
        Node::Select {
            options, selected, ..
        } => {
            if options.is_empty() || options.len() > MOST_OPTIONS {
                return Err(format!("a select has from 1 to {MOST_OPTIONS} options"));
            }
            if selected.is_some_and(|at| at as usize >= options.len()) {
                return Err("a select's chosen option is not one of its options".into());
            }
        }
        Node::Input { value, .. } if value.chars().count() > LONGEST_INPUT => {
            return Err(format!(
                "a field's text is at most {LONGEST_INPUT} characters"
            ));
        }
        Node::Ring { value, .. } if !(0. ..=1.).contains(value) => {
            return Err("a ring's value is from 0 to 1".into());
        }
        Node::List {
            count,
            rows,
            first,
            children,
            ..
        } => {
            if *count > MOST_ROWS || *rows == 0 || *rows > MOST_ROWS_SHOWN {
                return Err(format!(
                    "a list has at most {MOST_ROWS} rows, and shows from 1 to {MOST_ROWS_SHOWN}"
                ));
            }
            if u64::from(*first) + children.len() as u64 > u64::from(*count) {
                return Err("a list drew rows past its last".into());
            }
        }
        _ => {}
    }
    node.children().iter().try_for_each(check)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(json: &str) -> String {
        read(json).expect_err("refused")
    }

    #[test]
    fn a_tree_whose_parts_hold_what_they_may_not_is_refused() {
        assert!(
            problem(r#"{"kind":"menu-item","label":"Loose","icon":null,"disabled":false,"danger":false,"onSelect":null}"#)
                .contains("in a menu only")
        );
        assert!(
            problem(r#"{"kind":"menu","label":"M","icon":null,"variant":"ghost","size":"sm","children":[{"kind":"divider"},{"kind":"count","value":1}]}"#)
                .contains("actions and dividers only")
        );
        assert!(
            problem(r#"{"kind":"menu","label":"M","icon":null,"variant":"ghost","size":"sm","children":[]}"#)
                .contains("at least one action")
        );
        assert!(
            problem(r#"{"kind":"tooltip","text":"Hi","children":[{"kind":"divider"},{"kind":"divider"}]}"#)
                .contains("one part")
        );
        assert!(
            problem(r#"{"kind":"select","options":["A"],"selected":1,"placeholder":null,"onChange":null}"#)
                .contains("not one of its options")
        );
        assert!(
            problem(r#"{"kind":"select","options":[],"selected":null,"placeholder":null,"onChange":null}"#)
                .contains("from 1 to 100 options")
        );
        assert!(
            problem(r#"{"kind":"ring","value":1.5,"tone":"green","label":null}"#)
                .contains("from 0 to 1")
        );
        assert!(
            problem(r#"{"kind":"list","key":"l","count":3,"rows":2,"first":2,"children":[{"kind":"divider"},{"kind":"divider"}]}"#)
                .contains("past its last")
        );
        assert!(
            problem(r#"{"kind":"list","key":"l","count":3,"rows":21,"first":0,"children":[]}"#)
                .contains("shows from 1 to 20")
        );
        let long = "a".repeat(LONGEST_INPUT + 1);
        assert!(
            problem(&format!(
                r#"{{"kind":"input","key":"k","value":"{long}","placeholder":null,"icon":null,"onInput":null,"onSubmit":null}}"#
            ))
            .contains("at most 4096")
        );
    }

    #[test]
    fn a_tree_whose_parts_hold_what_they_may_is_read() {
        let tree = read(
            r#"{"kind":"stack","gap":1,"children":[
                {"kind":"tooltip","text":"Hi","children":[{"kind":"tag","label":"New","tone":"green","variant":"tint","icon":null}]},
                {"kind":"menu","label":null,"icon":"plus","variant":"ghost","size":"xs","children":[
                    {"kind":"menu-item","label":"One","icon":null,"disabled":false,"danger":false,"onSelect":3},
                    {"kind":"divider"}]},
                {"kind":"list","key":"l","count":30,"rows":5,"first":10,"children":[{"kind":"text","text":"10","tone":"default","size":"sm","weight":"regular"}]}
            ]}"#,
        )
        .expect("read")
        .expect("a tree");
        assert_eq!(tree.children().len(), 3);
    }
}
