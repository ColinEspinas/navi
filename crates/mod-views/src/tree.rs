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
}

impl Node {
    /// The parts it holds, for a layout.
    pub fn children(&self) -> &[Node] {
        match self {
            Node::Stack { children, .. } | Node::Row { children, .. } => children,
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

/// A function of the script that the tree last drawn calls, by its number:
/// what a click on a part runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
pub struct Handler(pub(crate) u32);

/// What the user did to a part of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// An item or a button was clicked.
    Click(Handler),
    /// A switch was flipped: what it should become.
    Switch(Handler, bool),
}

impl Event {
    pub(crate) fn handler(self) -> Handler {
        match self {
            Event::Click(handler) | Event::Switch(handler, _) => handler,
        }
    }
}

/// Reads a tree from what the script returned, as data: `None` for a view
/// that shows nothing.
pub(crate) fn read(json: &str) -> Result<Option<Node>, String> {
    serde_json::from_str(json).map_err(|error| format!("the view drew something unknown: {error}"))
}
