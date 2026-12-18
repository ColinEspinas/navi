//! Window layouts: what the window shows around the page, written as data.
//!
//! A layout is a JSON file a mod gives (see [`crate::mods`]). It says where
//! the sidebar is, what runs along the top of the window, and what the
//! sidebar holds, in order: the browser's own blocks (its toolbar, the
//! address, the tabs, the spaces), the slots where the views of mods go,
//! and views of named mods. It may offer options, a switch or a choice,
//! that change what it shows, and name the look the window takes: a
//! theme, a font, a material.
//!
//! The layouts the browser comes with are written the same way, in the
//! shipped mod `layouts`: the default one is data, as any other.
//!
//! The data only describes. The shell draws it: [`WindowLayout::arrange`]
//! reads a layout with the values the user chose for its options and the
//! mods there are, and gives the [`Arranged`] window, with nothing left to
//! decide but how to draw it. A block whose mod is missing is left out and
//! said to be missing; the tabs always have a place.

use crate::mods::ViewPlace;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The layout the window takes until the user chooses another, and when
/// the one they chose is gone.
pub const DEFAULT: &str = "layouts/sidebar-left";

/// The longest a layout's name and description are.
const NAME_LENGTH: usize = 60;
const DESCRIPTION_LENGTH: usize = 300;
/// The longest an option's label is, and a choice's.
const LABEL_LENGTH: usize = 40;
/// The most options a layout offers, and the most and least choices one
/// of them has.
const MOST_OPTIONS: usize = 8;
const CHOICES: std::ops::RangeInclusive<usize> = 2..=6;
/// The most blocks a sidebar holds.
const MOST_BLOCKS: usize = 24;

/// What the window shows around the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The side the sidebar stands on, when there is one.
    pub sidebar: Option<Side>,
    pub top: Top,
    /// The sidebar, or the bar at the top in a layout without one, is out
    /// of the way until the pointer reaches its edge of the window: it then
    /// slides in over the page, which keeps all of the window.
    pub autohide: bool,
}

impl Frame {
    /// What hides until the pointer reaches the edge, if anything does.
    pub fn hidden(self) -> Option<Hidden> {
        match (self.autohide, self.sidebar) {
            (false, _) => None,
            (true, Some(side)) => Some(Hidden::Sidebar(side)),
            (true, None) => Some(Hidden::Top),
        }
    }
}

/// What a layout hides until the pointer reaches its edge of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hidden {
    /// The sidebar, on this side.
    Sidebar(Side),
    /// The bar at the top.
    Top,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// What runs along the top of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Top {
    /// Nothing of the browser's: the address and the tabs are in the sidebar.
    Bare,
    /// A bar with the address. The tabs are in the sidebar.
    Address,
    /// A strip of tabs over a bar with the address.
    TabsOverAddress,
    /// One row with the address, then the tabs.
    OneRow,
}

impl Top {
    /// The top shows the address: no sidebar does.
    pub fn has_address(self) -> bool {
        self != Top::Bare
    }

    /// The top shows the tabs: no sidebar does.
    pub fn has_tabs(self) -> bool {
        matches!(self, Top::TabsOverAddress | Top::OneRow)
    }
}

/// A block of the browser's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Native {
    /// The row with the button that folds the sidebar, the buttons of the
    /// address, the downloads, and the views of mods for the toolbar.
    Toolbar,
    /// The address of the page in view.
    Address,
    /// The row that opens a new tab. Just before the tabs, it is their
    /// list's first row.
    NewTab,
    /// The tabs of the space shown. It takes the room the others leave.
    Tabs,
    /// The marks of the spaces, to go from one to another.
    Spaces,
    /// Room that grows: what follows it goes to the foot.
    Spacer,
}

impl Native {
    const ALL: [Native; 6] = [
        Native::Toolbar,
        Native::Address,
        Native::NewTab,
        Native::Tabs,
        Native::Spaces,
        Native::Spacer,
    ];

    /// How a layout names it.
    pub fn name(self) -> &'static str {
        match self {
            Native::Toolbar => "toolbar",
            Native::Address => "address",
            Native::NewTab => "new-tab",
            Native::Tabs => "tabs",
            Native::Spaces => "spaces",
            Native::Spacer => "spacer",
        }
    }

    fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|native| native.name() == name)
    }
}

/// What a block of the sidebar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Native(Native),
    /// The views mods give this place, those no block names, in the order
    /// of their mods.
    Slot(ViewPlace),
    /// A view of a mod, by the mod's id and the view's.
    View {
        id: String,
        view: String,
    },
}

/// A block of the sidebar, as the layout writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// What the options name it by.
    pub id: String,
    pub content: Content,
    /// Left out until an option shows it.
    pub hidden: bool,
}

/// What the window looks like in a layout, where the user did not choose.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    /// The name of a theme a mod gives.
    pub theme: Option<String>,
    /// The family of the font the browser's own interface is written in.
    pub font: Option<String>,
    pub material: Option<Material>,
}

/// What the window's background is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// The canvas colour, as it comes.
    Solid,
    /// What is behind the window shows through, blurred, where the system
    /// can do it.
    Blur,
}

/// An option a layout offers, shown under it in the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutOption {
    /// What the settings and `cx.layoutOptions()` name it by.
    pub key: String,
    pub label: String,
    pub description: String,
    pub kind: OptionKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OptionKind {
    Switch {
        default: bool,
        on: Patch,
        off: Patch,
    },
    Choice {
        choices: Vec<Choice>,
        /// The place of the default among the choices.
        default: usize,
    },
}

/// One of the values of a choice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
    patch: Patch,
}

/// What a value of an option changes in its layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Patch {
    sidebar: Option<Option<Side>>,
    top: Option<Top>,
    autohide: Option<bool>,
    hide: Vec<String>,
    show: Vec<String>,
}

/// The value of an option: a switch's, or a choice's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OptionValue {
    Switch(bool),
    Choice(String),
}

/// The values of a layout's options, by their keys.
pub type OptionValues = BTreeMap<String, OptionValue>;

impl LayoutOption {
    /// What the option is until the user says.
    pub fn default_value(&self) -> OptionValue {
        match &self.kind {
            OptionKind::Switch { default, .. } => OptionValue::Switch(*default),
            OptionKind::Choice { choices, default } => {
                OptionValue::Choice(choices[*default].value.clone())
            }
        }
    }

    /// `value` if it is one this option can take, else its default.
    pub fn value_of(&self, value: Option<&OptionValue>) -> OptionValue {
        match (&self.kind, value) {
            (OptionKind::Switch { .. }, Some(OptionValue::Switch(on))) => OptionValue::Switch(*on),
            (OptionKind::Choice { choices, .. }, Some(OptionValue::Choice(chosen)))
                if choices.iter().any(|choice| choice.value == *chosen) =>
            {
                OptionValue::Choice(chosen.clone())
            }
            _ => self.default_value(),
        }
    }

    fn patch(&self, value: &OptionValue) -> Option<&Patch> {
        match (&self.kind, value) {
            (OptionKind::Switch { on, .. }, OptionValue::Switch(true)) => Some(on),
            (OptionKind::Switch { off, .. }, OptionValue::Switch(false)) => Some(off),
            (OptionKind::Choice { choices, .. }, OptionValue::Choice(chosen)) => choices
                .iter()
                .find(|choice| choice.value == *chosen)
                .map(|choice| &choice.patch),
            _ => None,
        }
    }
}

/// A layout, as a mod gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowLayout {
    /// The mod's id and the file's name without `.json`: `layouts/compact`.
    id: String,
    /// The file's name without `.json`.
    stem: String,
    name: String,
    description: String,
    frame: Frame,
    sidebar: Vec<Block>,
    options: Vec<LayoutOption>,
    look: Look,
}

/// Whether the view a block names can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Shown,
    /// No mod has that id.
    NotInstalled,
    /// The mod is turned off.
    Off,
    /// The mod has no view of that id.
    NoView,
}

/// A block left out because what it shows is missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missing {
    /// The block's id.
    pub block: String,
    /// The mod it needs.
    pub id: String,
    pub view: String,
    pub why: Availability,
}

/// What the sidebar of the window holds, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    Native(Native),
    Slot(ViewPlace),
    View { id: String, view: String },
}

/// A layout with its options' values, as a window draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arranged {
    pub id: String,
    pub name: String,
    pub frame: Frame,
    /// What the sidebar holds, in order: nothing without a sidebar.
    pub sidebar: Vec<Placed>,
    /// The value of every option of the layout.
    pub options: OptionValues,
    pub look: Look,
    /// The blocks left out because their mod is missing.
    pub missing: Vec<Missing>,
    /// The layout left the tabs nowhere: they were put at the end of its
    /// sidebar, or at the top.
    pub tabs_added: bool,
}

impl Arranged {
    /// The views of mods its blocks name, by mod and view: those are not
    /// also in a slot.
    pub fn named_views(&self) -> BTreeSet<(String, String)> {
        self.sidebar
            .iter()
            .filter_map(|placed| match placed {
                Placed::View { id, view } => Some((id.clone(), view.clone())),
                _ => None,
            })
            .collect()
    }

    /// The sidebar holds this block of the browser's own.
    pub fn has(&self, native: Native) -> bool {
        self.sidebar.contains(&Placed::Native(native))
    }
}

impl WindowLayout {
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The same layout, given by the mod `mod_id`.
    pub fn of_mod(&self, mod_id: &str) -> Self {
        Self {
            id: format!("{mod_id}/{}", self.stem),
            ..self.clone()
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn options(&self) -> &[LayoutOption] {
        &self.options
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    pub fn blocks(&self) -> &[Block] {
        &self.sidebar
    }

    /// The mods the layout's blocks name, by id.
    pub fn mods_named(&self) -> BTreeSet<&str> {
        self.sidebar
            .iter()
            .filter_map(|block| match &block.content {
                Content::View { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The layout as a window draws it: with `values` for its options,
    /// each that is missing or cannot be taken being its default, and
    /// `available` saying whether a mod's view can be shown.
    ///
    /// The address and the tabs are in one place: the top's, when it shows
    /// them. The tabs are always somewhere: a layout that would leave them
    /// nowhere has them at the end of its sidebar, or at the top without
    /// one.
    pub fn arrange(
        &self,
        values: &OptionValues,
        available: impl Fn(&str, &str) -> Availability,
    ) -> Arranged {
        let mut frame = self.frame;
        let mut hidden: BTreeSet<&str> = self
            .sidebar
            .iter()
            .filter(|block| block.hidden)
            .map(|block| block.id.as_str())
            .collect();
        let mut options = OptionValues::new();
        for option in &self.options {
            let value = option.value_of(values.get(&option.key));
            if let Some(patch) = option.patch(&value) {
                if let Some(sidebar) = patch.sidebar {
                    frame.sidebar = sidebar;
                }
                if let Some(top) = patch.top {
                    frame.top = top;
                }
                if let Some(autohide) = patch.autohide {
                    frame.autohide = autohide;
                }
                for id in &patch.hide {
                    hidden.insert(id);
                }
                for id in &patch.show {
                    hidden.remove(id.as_str());
                }
            }
            options.insert(option.key.clone(), value);
        }

        let mut sidebar = Vec::new();
        let mut missing = Vec::new();
        let mut tabs_added = false;
        if frame.sidebar.is_some() {
            for block in &self.sidebar {
                if hidden.contains(block.id.as_str()) {
                    continue;
                }
                let placed = match &block.content {
                    // One place each: the top's when it has them.
                    Content::Native(Native::Address) if frame.top.has_address() => continue,
                    Content::Native(Native::Tabs | Native::NewTab) if frame.top.has_tabs() => {
                        continue;
                    }
                    Content::Native(native) => Placed::Native(*native),
                    Content::Slot(place) => Placed::Slot(*place),
                    Content::View { id, view } => match available(id, view) {
                        Availability::Shown => Placed::View {
                            id: id.clone(),
                            view: view.clone(),
                        },
                        why => {
                            missing.push(Missing {
                                block: block.id.clone(),
                                id: id.clone(),
                                view: view.clone(),
                                why,
                            });
                            continue;
                        }
                    },
                };
                sidebar.push(placed);
            }
        }
        let tabs_somewhere =
            frame.top.has_tabs() || sidebar.contains(&Placed::Native(Native::Tabs));
        if !tabs_somewhere {
            tabs_added = true;
            match frame.sidebar {
                Some(_) => sidebar.push(Placed::Native(Native::Tabs)),
                None => frame.top = Top::TabsOverAddress,
            }
        }
        Arranged {
            id: self.id.clone(),
            name: self.name.clone(),
            frame,
            sidebar,
            options,
            look: self.look.clone(),
            missing,
            tabs_added,
        }
    }

    /// Reads a layout, the file `file` of the mod `mod_id`. The whole of it
    /// is refused for one thing that cannot be followed, with words that
    /// say which, as a manifest is.
    pub fn read(mod_id: &str, file: &str, json: &str) -> Result<Self, String> {
        let stem = file.strip_suffix(".json").unwrap_or(file);
        let json = json.trim_start_matches('\u{feff}');
        let written: Written = serde_json::from_str(json).map_err(|error| error.to_string())?;

        let name = written.name.trim();
        if name.is_empty() || name.chars().count() > NAME_LENGTH {
            return Err(format!("the name must be 1 to {NAME_LENGTH} characters"));
        }
        if written.description.chars().count() > DESCRIPTION_LENGTH {
            return Err(format!(
                "the description is longer than {DESCRIPTION_LENGTH} characters"
            ));
        }
        let frame = Frame {
            sidebar: written
                .window
                .sidebar
                .as_deref()
                .map(side_named)
                .transpose()?
                .unwrap_or(Some(Side::Left)),
            top: written
                .window
                .top
                .as_deref()
                .map(top_named)
                .transpose()?
                .unwrap_or(Top::Bare),
            autohide: written.window.autohide.unwrap_or(false),
        };

        if written.sidebar.len() > MOST_BLOCKS {
            return Err(format!("the sidebar holds at most {MOST_BLOCKS} blocks"));
        }
        let mut sidebar: Vec<Block> = Vec::with_capacity(written.sidebar.len());
        for (place, entry) in written.sidebar.into_iter().enumerate() {
            let block = entry
                .read()
                .map_err(|problem| format!("sidebar, block {}: {problem}", place + 1))?;
            if sidebar.iter().any(|had| had.id == block.id) {
                return Err(format!(
                    "sidebar: two blocks have the id {:?}: give one an \"id\" of its own",
                    block.id
                ));
            }
            if block.content != Content::Native(Native::Spacer)
                && sidebar.iter().any(|had| had.content == block.content)
            {
                return Err(format!(
                    "sidebar: {} is there twice",
                    describe(&block.content)
                ));
            }
            sidebar.push(block);
        }

        if written.options.len() > MOST_OPTIONS {
            return Err(format!("a layout offers at most {MOST_OPTIONS} options"));
        }
        let ids: BTreeSet<&str> = sidebar.iter().map(|block| block.id.as_str()).collect();
        let options = written
            .options
            .into_iter()
            .map(|(key, entry)| {
                entry
                    .read(&key, &ids)
                    .map_err(|problem| format!("the option {key:?}: {problem}"))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let look = written.look.read()?;
        let layout = Self {
            id: format!("{mod_id}/{stem}"),
            stem: stem.to_string(),
            name: name.to_string(),
            description: written.description.trim().to_string(),
            frame,
            sidebar,
            options,
            look,
        };
        // As it comes, it has a place for the tabs: a layout that forgot
        // them is more likely a mistake than meant.
        let arranged = layout.arrange(&OptionValues::new(), |_, _| Availability::Shown);
        if arranged.tabs_added {
            return Err(
                "the tabs are nowhere: put a \"tabs\" block in the sidebar, or have the top \
                 show them"
                    .into(),
            );
        }
        Ok(layout)
    }
}

/// What a block shows, as the words about it say it.
fn describe(content: &Content) -> String {
    match content {
        Content::Native(native) => format!("the block {:?}", native.name()),
        Content::Slot(place) => format!("the slot {:?}", place.name()),
        Content::View { id, view } => format!("the view {view:?} of {id:?}"),
    }
}

fn side_named(name: &str) -> Result<Option<Side>, String> {
    match name {
        "left" => Ok(Some(Side::Left)),
        "right" => Ok(Some(Side::Right)),
        "none" => Ok(None),
        other => Err(format!(
            "the sidebar is \"left\", \"right\" or \"none\", not {other:?}"
        )),
    }
}

fn top_named(name: &str) -> Result<Top, String> {
    match name {
        "none" => Ok(Top::Bare),
        "address" => Ok(Top::Address),
        "tabs-over-address" => Ok(Top::TabsOverAddress),
        "one-row" => Ok(Top::OneRow),
        other => Err(format!(
            "the top is \"none\", \"address\", \"tabs-over-address\" or \"one-row\", not \
             {other:?}"
        )),
    }
}

/// Whether `id` can name a mod or a view: small letters, digits and `-`,
/// starting with a letter.
pub fn is_name(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && id.len() <= 40
        && chars.all(|char| char.is_ascii_lowercase() || char.is_ascii_digit() || char == '-')
}

/// Whether `key` can name an option: `^[a-z_][a-z0-9_]*$`, as herdr has it.
fn is_key(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_lowercase() || first == '_')
        && key.len() <= 32
        && chars.all(|char| char.is_ascii_lowercase() || char.is_ascii_digit() || char == '_')
        && key != "__proto__"
}

/// A layout as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    window: WrittenWindow,
    #[serde(default)]
    sidebar: Vec<WrittenBlock>,
    /// In the order written: the settings show them so.
    #[serde(default)]
    options: indexmap_like::Ordered<WrittenOption>,
    #[serde(default)]
    look: WrittenLook,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenWindow {
    sidebar: Option<String>,
    top: Option<String>,
    autohide: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenBlock {
    id: Option<String>,
    block: Option<String>,
    slot: Option<String>,
    #[serde(rename = "mod")]
    of_mod: Option<String>,
    view: Option<String>,
    #[serde(default)]
    hidden: bool,
}

impl WrittenBlock {
    fn read(self) -> Result<Block, String> {
        let content = match (self.block, self.slot, self.of_mod) {
            (Some(name), None, None) => Content::Native(Native::named(&name).ok_or_else(|| {
                format!(
                    "there is no block {name:?}: the browser's are {}",
                    Native::ALL
                        .map(|native| format!("{:?}", native.name()))
                        .join(", ")
                )
            })?),
            (None, Some(name), None) => {
                let place = ViewPlace::named(&name)
                    .filter(|place| place.in_sidebar())
                    .ok_or_else(|| {
                        format!(
                            "there is no slot {name:?} in the sidebar: it has \"sidebar-top\" \
                             and \"sidebar-bottom\""
                        )
                    })?;
                Content::Slot(place)
            }
            (None, None, Some(id)) => {
                if !is_name(&id) {
                    return Err(format!("{id:?} is not the id of a mod"));
                }
                let view = self.view.clone().unwrap_or_else(|| "sidebar".to_string());
                if !is_name(&view) {
                    return Err(format!("{view:?} is not the id of a view"));
                }
                Content::View { id, view }
            }
            _ => {
                return Err(
                    "a block has one of \"block\", \"slot\" or \"mod\", and only one".into(),
                );
            }
        };
        if self.view.is_some() && !matches!(content, Content::View { .. }) {
            return Err("only a block of a mod names a \"view\"".into());
        }
        let id = match self.id {
            Some(id) if is_name(&id) => id,
            Some(id) => {
                return Err(format!(
                    "{id:?} is not an id: use small letters, digits and -"
                ));
            }
            None => match &content {
                Content::Native(native) => native.name().to_string(),
                Content::Slot(place) => place.name().to_string(),
                Content::View { id, view } => format!("{id}-{view}"),
            },
        };
        Ok(Block {
            id,
            content,
            hidden: self.hidden,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenOption {
    kind: String,
    label: String,
    #[serde(default)]
    description: String,
    default: serde_json::Value,
    #[serde(default)]
    choices: Vec<WrittenChoice>,
    #[serde(default)]
    set: BTreeMap<String, WrittenPatch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenChoice {
    value: String,
    label: String,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenPatch {
    #[serde(default)]
    window: WrittenWindow,
    #[serde(default)]
    hide: Vec<String>,
    #[serde(default)]
    show: Vec<String>,
}

impl WrittenPatch {
    fn read(self, ids: &BTreeSet<&str>) -> Result<Patch, String> {
        for id in self.hide.iter().chain(&self.show) {
            if !ids.contains(id.as_str()) {
                return Err(format!("no block of the sidebar has the id {id:?}"));
            }
        }
        Ok(Patch {
            sidebar: self.window.sidebar.as_deref().map(side_named).transpose()?,
            top: self.window.top.as_deref().map(top_named).transpose()?,
            autohide: self.window.autohide,
            hide: self.hide,
            show: self.show,
        })
    }
}

impl WrittenOption {
    fn read(self, key: &str, ids: &BTreeSet<&str>) -> Result<LayoutOption, String> {
        if !is_key(key) {
            return Err("a key is small letters, digits and _, starting with a letter or _".into());
        }
        let label = self.label.trim().to_string();
        if label.is_empty() || label.chars().count() > LABEL_LENGTH {
            return Err(format!("the label must be 1 to {LABEL_LENGTH} characters"));
        }
        if self.description.chars().count() > DESCRIPTION_LENGTH {
            return Err(format!(
                "the description is longer than {DESCRIPTION_LENGTH} characters"
            ));
        }
        let mut set = self.set;
        let kind = match self.kind.as_str() {
            "switch" => {
                let default = self
                    .default
                    .as_bool()
                    .ok_or("a switch's default is true or false")?;
                if !self.choices.is_empty() {
                    return Err("a switch has no \"choices\"".into());
                }
                let on = set.remove("on").unwrap_or_default().read(ids)?;
                let off = set.remove("off").unwrap_or_default().read(ids)?;
                OptionKind::Switch { default, on, off }
            }
            "choice" => {
                if !CHOICES.contains(&self.choices.len()) {
                    return Err(format!(
                        "a choice has {} to {} choices",
                        CHOICES.start(),
                        CHOICES.end()
                    ));
                }
                let mut choices: Vec<Choice> = Vec::with_capacity(self.choices.len());
                for choice in self.choices {
                    let value = choice.value.trim().to_string();
                    let label = choice.label.trim().to_string();
                    if value.is_empty() || label.is_empty() || label.chars().count() > LABEL_LENGTH
                    {
                        return Err(format!(
                            "each choice has a value and a label of 1 to {LABEL_LENGTH} characters"
                        ));
                    }
                    if choices.iter().any(|had| had.value == value) {
                        return Err(format!("the value {value:?} is there twice"));
                    }
                    let patch = set.remove(&value).unwrap_or_default().read(ids)?;
                    choices.push(Choice {
                        value,
                        label,
                        patch,
                    });
                }
                let default = self
                    .default
                    .as_str()
                    .and_then(|default| choices.iter().position(|choice| choice.value == default))
                    .ok_or("the default is the value of one of the choices")?;
                OptionKind::Choice { choices, default }
            }
            other => {
                return Err(format!(
                    "the kind is \"switch\" or \"choice\", not {other:?}"
                ));
            }
        };
        if let Some(value) = set.keys().next() {
            return Err(format!(
                "\"set\" names {value:?}, which the option cannot be"
            ));
        }
        Ok(LayoutOption {
            key: key.to_string(),
            label,
            description: self.description.trim().to_string(),
            kind,
        })
    }
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenLook {
    theme: Option<String>,
    font: Option<String>,
    material: Option<String>,
}

impl WrittenLook {
    fn read(self) -> Result<Look, String> {
        let words = |field: &str, value: Option<String>| -> Result<Option<String>, String> {
            match value.map(|value| value.trim().to_string()) {
                Some(value) if value.is_empty() || value.chars().count() > NAME_LENGTH => Err(
                    format!("look: the {field} must be 1 to {NAME_LENGTH} characters"),
                ),
                value => Ok(value),
            }
        };
        let material = match self.material.as_deref() {
            None => None,
            Some("solid") => Some(Material::Solid),
            Some("blur") => Some(Material::Blur),
            Some(other) => {
                return Err(format!(
                    "look: the material is \"solid\" or \"blur\", not {other:?}"
                ));
            }
        };
        Ok(Look {
            theme: words("theme", self.theme)?,
            font: words("font", self.font)?,
            material,
        })
    }
}

/// A JSON object read in the order its keys are written, which serde's
/// maps do not keep.
mod indexmap_like {
    use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
    use std::{fmt, marker::PhantomData};

    pub struct Ordered<T>(Vec<(String, T)>);

    impl<T> Default for Ordered<T> {
        fn default() -> Self {
            Self(Vec::new())
        }
    }

    impl<T> Ordered<T> {
        pub fn len(&self) -> usize {
            self.0.len()
        }
    }

    impl<T> IntoIterator for Ordered<T> {
        type Item = (String, T);
        type IntoIter = std::vec::IntoIter<(String, T)>;

        fn into_iter(self) -> Self::IntoIter {
            self.0.into_iter()
        }
    }

    impl<'de, T: Deserialize<'de>> Deserialize<'de> for Ordered<T> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Entries<T>(PhantomData<T>);
            impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
                type Value = Ordered<T>;

                fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                    formatter.write_str("an object")
                }

                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                    let mut entries: Vec<(String, T)> = Vec::new();
                    while let Some((key, value)) = map.next_entry::<String, T>()? {
                        if entries.iter().any(|(had, _)| *had == key) {
                            return Err(serde::de::Error::custom(format!(
                                "{key:?} is there twice"
                            )));
                        }
                        entries.push((key, value));
                    }
                    Ok(Ordered(entries))
                }
            }
            deserializer.deserialize_map(Entries(PhantomData))
        }
    }
}

#[cfg(test)]
mod tests;
