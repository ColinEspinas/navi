//! A context menu: what can be done with what the user pointed at, opened
//! where the pointer is.
//!
//! What a menu offers is its caller's to say, as groups of [`Item`]s: see
//! [`crate::page_menu`] for a place in a page or a text field of the
//! browser's own, and [`crate::tab_menu`] for a tab. The menu itself is
//! fndn's, and decides nothing: it tells the shell which action was pointed
//! at or chosen, as an [`Intent`].
//!
//! While it is open the keys are the menu's: the arrows move over the
//! actions that can be taken, Home and End go to the first and the last of
//! them, a letter to the next one that starts with it, Enter or Space takes
//! the one they are on, and Escape closes the menu. The keys an action
//! shows at its end take it too, as in the system's own menus: those of a
//! command, as the user's keymap has them, which do the same to what the
//! menu is about (see [`Item::shortcut`]).
//!
//! An item can hold a sub-menu ([`Item::sub_menu`]), which opens beside it
//! when it is pointed at or taken, or with the right arrow, and closes with
//! the left arrow or Escape. Its actions are counted by themselves, from 0.
//!
//! The menu is drawn by the browser, as menus are in the browsers of the
//! systems that have no one look for them. It keeps the ways of the system
//! it runs on all the same: see [`ASKED_ON_PRESS`].

use crate::shell::{Intent, IntentHandler};
use browser_core::{Chord, Command, Invocation, Keymap, SpaceId, windows::WindowKey};
use engine::Edit;
use fndn::{MenuItem, MenuKey, MenuPanel, menu_key};
use gpui::{
    App, Bounds, DispatchPhase, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Pixels, Point, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _,
};
use std::{cell::Cell, rc::Rc};

/// Whether a menu is asked for as the pointer's other button goes down,
/// rather than as it comes up: the way of the system, which fndn knows.
pub const ASKED_ON_PRESS: bool = MenuPanel::ASKED_ON_PRESS;

/// What an action of a menu does. Those of a tab's menu are done to that
/// tab, those of a page's to the page it was asked in.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Opens the sub-menu of its item: no action of its own.
    OpenSubMenu,
    /// Opens an address in a new tab, behind the one in view.
    Open(String),
    /// Shows an address in a peek, over the page the menu is about.
    Peek(String),
    /// Keeps the file at an address in the downloads.
    Download(String),
    /// Puts a text on the clipboard, and tells the user so in these words.
    Copy {
        text: String,
        told: &'static str,
    },
    /// Puts the image at this address of the page on the clipboard.
    CopyImage(String),
    /// Searches the web for a text, in a new tab.
    Search(String),
    /// Searches this engine for the image at this address of the page, in a
    /// new tab.
    SearchImage {
        engine: std::sync::Arc<browser_core::address::SearchEngine>,
        image: String,
    },
    /// Edits the text the user is in, in the page.
    Edit(Edit),
    /// Writes this word in place of the misspelled one the menu was asked
    /// on.
    Correct(String),
    /// Has the spelling checker know this word from now on.
    LearnWord(String),
    Run(Command),
    /// Opens the developer tools on what is at this place of the page.
    Inspect((i32, i32)),
    /// Loads the tab's page again.
    ReloadTab,
    /// Opens the tab's address in one more tab, next to it.
    DuplicateTab,
    /// Pins the tab: it goes after the tabs that are pinned already.
    PinTab,
    /// Unpins the tab: it goes before the tabs that are not pinned.
    UnpinTab,
    /// Makes the tab a favorite, shown in every space.
    AddToFavorites,
    /// Takes the favorite out of the favorites: it becomes a tab of the
    /// space shown.
    RemoveFromFavorites,
    /// Adds this text of the tab's page, quoted, with a link to the page,
    /// to the note open or a new one; or the link alone, with no text.
    AddToNotes(Option<String>),
    /// Moves the web panel the menu is about one place up its column, or
    /// down.
    ShiftPanel {
        earlier: bool,
    },
    /// Has the web panel the menu is about ask sites for their mobile
    /// version, or no longer.
    PanelMobile(bool),
    /// Takes the web panel the menu is about away.
    RemovePanel,
    /// Opens the address of the app window's page in the window in front.
    OpenAppInBrowser,
    /// Asks whether to uninstall the app of the window, and does.
    UninstallApp,
    /// Puts the tab to sleep: its page closes until it is gone to again.
    SleepTab,
    /// Mutes the tab, or lets it be heard again.
    ToggleMuted,
    CloseTab,
    /// Closes a pinned tab for good, which its close button puts back to
    /// its pinned address.
    UnpinAndClose,
    /// Closes every tab but this one and the pinned ones.
    CloseOtherTabs,
    /// Shows the tab beside the active one, in a split, and moves to it.
    /// On the active tab itself, it is shown beside a new tab.
    SplitWith,
    /// Ends the split the tab is in.
    Unsplit,
    /// The tab leaves its split, which the others stay in.
    LeaveSplit,
    /// Moves the tab to this space, after the tabs of its kind there. A tab
    /// in a split asks first whether its split goes with it.
    MoveToSpace(SpaceId),
    /// Moves the split the tab is in to this space, whole.
    MoveSplitToSpace(SpaceId),
    /// Moves the tab alone to this space, out of its split.
    MoveTabAloneToSpace(SpaceId),
    /// Moves the tab to a new window beside this one, on the space it is
    /// in. A pinned tab or a favorite shows there.
    MoveToNewWindow,
    /// Moves the tab to this other window, after the tabs of the space it
    /// shows. A pinned tab or a favorite shows there.
    MoveToWindow(WindowKey),
    /// Has the space of the tab claim the site of its address, its links
    /// from outside opening there, or no longer when `false`.
    ClaimSite(bool),
    /// Shows this space in the window.
    ShowSpace(SpaceId),
    /// Opens the card that names and marks the space the menu is about.
    EditSpace,
    /// Deletes the space the menu is about, and closes its tabs: the user
    /// is asked first when it has some.
    DeleteSpace,
    /// Takes the pinned tab back to its pinned address.
    BackToPinned,
    /// Makes the address the pinned tab is at its pinned address.
    PinHere,
    /// Has the user give the tab a name of their own.
    RenameTab,
    /// Takes back the name the user gave the tab.
    ResetTabName,
    /// Changes the name of the folder the menu is about, in its row.
    RenameFolder,
    /// Deletes the folder the menu is about, and closes its tabs.
    DeleteFolder,
    /// Puts the tab in a new group, or a pinned tab in a new folder, and
    /// has the user name it; on tabs picked together, all of them.
    GroupTab,
    /// Takes the tab out of its group, to stand after it.
    RemoveFromGroup,
    /// Makes the group the menu is about a folder of the pinned tabs.
    PinGroup,
    UnpinFolder,
    /// Takes the tabs of the group the menu is about out of it, where it
    /// stood, and the group goes.
    Ungroup,
    /// Opens the card that names and marks the folder or the group the
    /// menu is about: its icon and its colour.
    EditFolder,
    /// Closes the tabs of the group the menu is about, and the group goes.
    CloseGroup,
    /// Opens a tab in a new group, and has the user name the group.
    NewGroup,
    /// Does this to the live folder the menu is about.
    Live(crate::sidebar_live::LiveAction),
}

/// One action of a menu, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: SharedString,
    /// The keys that do the same, shown at the item's end as the system
    /// writes them: `⇧⌘T` on a Mac, `Ctrl+Shift+T` elsewhere.
    pub keys: Option<Chord>,
    /// The action can be taken now.
    pub enabled: bool,
    /// The action is one of a set of which one is chosen, and whether it is
    /// the one.
    pub radio: Option<bool>,
    pub action: Action,
    /// The groups of the sub-menu it opens, when it opens one.
    pub sub_menu: Option<Vec<Group>>,
}

/// A group of a sub-menu: its actions, ruled off from the others, under a
/// heading that names what they are when they are of a kind the others are
/// not (spaces, windows).
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub heading: Option<SharedString>,
    pub items: Vec<Item>,
}

impl Group {
    pub fn headed(heading: impl Into<SharedString>, items: Vec<Item>) -> Self {
        Self {
            heading: Some(heading.into()),
            items,
        }
    }
}

impl From<Vec<Item>> for Group {
    fn from(items: Vec<Item>) -> Self {
        Self {
            heading: None,
            items,
        }
    }
}

/// A sub-menu open in a menu: the item that opened it, counted through the
/// menu's groups, and the action of the sub-menu the highlight is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSubMenu {
    pub of: usize,
    pub highlighted: Option<usize>,
}

impl Item {
    pub fn new(label: impl Into<SharedString>, action: Action) -> Self {
        Self {
            label: label.into(),
            keys: None,
            enabled: true,
            radio: None,
            action,
            sub_menu: None,
        }
    }

    /// An item that opens a sub-menu of `groups`: it can be taken while
    /// one of them can.
    pub fn sub_menu(
        label: impl Into<SharedString>,
        groups: impl IntoIterator<Item = impl Into<Group>>,
    ) -> Self {
        let groups: Vec<Group> = groups.into_iter().map(Into::into).collect();
        let enabled = groups
            .iter()
            .flat_map(|group| &group.items)
            .any(|item| item.enabled);
        Self {
            sub_menu: Some(groups),
            ..Self::new(label, Action::OpenSubMenu)
        }
        .enabled(enabled)
    }

    /// The action of its sub-menu at `line`, counted through its groups.
    pub fn in_sub_menu(&self, line: usize) -> Option<&Item> {
        self.sub_items().nth(line)
    }

    /// The actions of its sub-menu, through its groups.
    pub fn sub_items(&self) -> impl Iterator<Item = &Item> {
        self.sub_menu
            .iter()
            .flatten()
            .flat_map(|group| &group.items)
    }

    pub fn keys(mut self, keys: Option<Chord>) -> Self {
        self.keys = keys;
        self
    }

    /// Shows the keys `keymap` gives `command`, as the user set them in the
    /// settings: none when it has none. Only for an item that does what the
    /// command's keys do, to what the menu is about.
    pub fn shortcut(self, keymap: &Keymap, command: impl Into<Invocation>) -> Self {
        self.keys(keymap.chord_for(command).cloned())
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Makes the action one of a set of which one is chosen, `chosen`
    /// saying whether it is the one.
    pub fn radio(mut self, chosen: bool) -> Self {
        self.radio = Some(chosen);
        self
    }
}

/// The items as fndn's menu keys see them: each label, and whether it can
/// be taken.
fn actions<'a>(items: &[&'a Item]) -> Vec<(&'a str, bool)> {
    items
        .iter()
        .map(|item| (item.label.as_ref(), item.enabled))
        .collect()
}

/// The action after `from` that can be taken, going `forward` or back, and
/// around the ends. From nowhere, the first, or the last going back.
pub fn step(items: &[&Item], from: Option<usize>, forward: bool) -> Option<usize> {
    fndn::menu_step(&actions(items), from, forward)
}

/// The first action of a menu that can be taken, counted through its
/// groups: where the highlight is when the menu was asked for with the keys.
pub fn first(groups: &[Vec<Item>]) -> Option<usize> {
    let items: Vec<&Item> = groups.iter().flatten().collect();
    step(&items, None, true)
}

/// The first action of the sub-menu of `item` that can be taken, as
/// [`first`] has it for a menu.
pub fn first_in_sub_menu(item: &Item) -> Option<usize> {
    let items: Vec<&Item> = item.sub_items().collect();
    step(&items, None, true)
}

/// Every action of a menu of `groups`, those of its sub-menus too, to be
/// changed by `change`.
pub fn each_item(groups: &mut [Vec<Item>], mut change: impl FnMut(&mut Item)) {
    for item in groups.iter_mut().flatten() {
        change(item);
        for sub in item.sub_menu.iter_mut().flatten() {
            sub.items.iter_mut().for_each(&mut change);
        }
    }
}

/// The action whose keys are `chord`, among `items` and their sub-menus,
/// when it can be taken: pressed while the menu is open, they take it, as
/// in the system's menus. An item's own come before those of a sub-menu.
pub fn chosen_by(items: &[&Item], chord: &Chord) -> Option<Intent> {
    let shows = |item: &Item| item.enabled && item.keys.as_ref() == Some(chord);
    if let Some(action) = items.iter().position(|item| shows(item)) {
        return Some(Intent::ChooseInMenu(action));
    }
    items.iter().enumerate().find_map(|(of, item)| {
        item.sub_items()
            .position(shows)
            .map(|line| Intent::ChooseInSubMenu { of, line })
    })
}

/// The action a letter typed in a menu goes to: the next one after `from`
/// that can be taken and whose label starts with it, around the ends.
/// `None` when no action does: the highlight stays where it is.
#[cfg(test)]
fn typed(items: &[&Item], from: Option<usize>, letter: char) -> Option<usize> {
    fndn::menu_typed(&actions(items), from, letter)
}

/// What a key means to an open menu whose highlight is on `highlighted`,
/// with `sub` open in it, as fndn's menu has it. `None` for a key that is
/// not the menu's. A key of the menu may have nothing to do: Enter with the
/// highlight nowhere, a letter no action starts with.
pub fn keyed(
    event: &KeyDownEvent,
    items: &[&Item],
    highlighted: Option<usize>,
    sub: Option<OpenSubMenu>,
) -> Option<Option<Intent>> {
    let pressed = event.keystroke.key.as_str();
    if let Some(sub) = sub {
        let of = items.get(sub.of)?;
        let sub_items: Vec<&Item> = of.sub_items().collect();
        return match pressed {
            "left" | "escape" => Some(Some(Intent::CloseSubMenu)),
            "right" => Some(None),
            _ => {
                let key = menu_key(event, &actions(&sub_items), sub.highlighted)?;
                Some(key.map(|key| match key {
                    MenuKey::Point(to) => Intent::PointInSubMenu(to),
                    MenuKey::Choose(line) => Intent::ChooseInSubMenu { of: sub.of, line },
                    MenuKey::Dismiss => Intent::CloseSubMenu,
                }))
            }
        };
    }
    if pressed == "right" {
        let opens = highlighted.filter(|at| {
            items
                .get(*at)
                .is_some_and(|item| item.sub_menu.is_some() && item.enabled)
        });
        return Some(opens.map(Intent::ChooseInMenu));
    }
    let key = menu_key(event, &actions(items), highlighted)?;
    Some(key.map(|key| match key {
        MenuKey::Point(to) => Intent::PointInMenu(to),
        MenuKey::Choose(action) => Intent::ChooseInMenu(action),
        MenuKey::Dismiss => Intent::DismissMenu,
    }))
}

#[derive(IntoElement)]
pub struct ContextMenu {
    groups: Vec<Vec<Item>>,
    highlighted: Option<usize>,
    sub: Option<OpenSubMenu>,
    /// The menu is open: one that is leaving takes neither keys nor presses.
    open: bool,
    focus: Option<FocusHandle>,
    on_intent: IntentHandler,
}

impl ContextMenu {
    /// `focus` is what has the keys while the menu is open. Without one the
    /// menu takes no keys: whoever has them asks [`keyed`] what they mean.
    pub fn new(
        groups: Vec<Vec<Item>>,
        highlighted: Option<usize>,
        open: bool,
        focus: Option<FocusHandle>,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            groups,
            highlighted,
            sub: None,
            open,
            focus,
            on_intent,
        }
    }

    /// Has `sub` open in the menu.
    pub fn sub_menu(mut self, sub: Option<OpenSubMenu>) -> Self {
        self.sub = sub;
        self
    }
}

/// The line of a menu for `item`, as fndn draws it.
fn line(item: &Item) -> MenuItem {
    let line = MenuItem::new(item.label.clone())
        .keys(item.keys.as_ref().map(ToString::to_string))
        .disabled(!item.enabled);
    match item.radio {
        Some(chosen) => line.radio(chosen),
        None => line,
    }
}

/// The panel of `groups`, a rule between two of them.
fn panel_of(id: &'static str, groups: &[Group]) -> MenuPanel {
    let mut panel = MenuPanel::new(id);
    for (at, group) in groups.iter().enumerate() {
        if at > 0 {
            panel = panel.separator();
        }
        if let Some(heading) = &group.heading {
            panel = panel.label(heading.clone());
        }
        for item in &group.items {
            panel = panel.item(line(item));
        }
    }
    panel
}

impl RenderOnce for ContextMenu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        // Where the sub-menu open was last laid out: a press there is in the
        // menu, though not in the panel.
        let sub_bounds = window
            .use_keyed_state("context-sub-menu-bounds", cx, |_, _| {
                Rc::new(Cell::new(None::<Bounds<Pixels>>))
            })
            .read(cx)
            .clone();
        if self.sub.is_none() {
            sub_bounds.set(None);
        }
        let intent = |on_intent: &IntentHandler| {
            let on_intent = on_intent.clone();
            move |intent: Intent, window: &mut Window, cx: &mut App| {
                if open {
                    on_intent(intent, window, cx);
                }
            }
        };
        let on_key = {
            let tell = intent(&self.on_intent);
            let items: Vec<Item> = self.groups.iter().flatten().cloned().collect();
            let highlighted = self.highlighted;
            let sub = self.sub;
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let items: Vec<&Item> = items.iter().collect();
                // The keys an action shows take it: a key that is not the
                // menu's own (an arrow, a letter, Enter) is looked for
                // among them before it goes on to the commands, which
                // would act on what is under the pointer, the menu.
                let shown = || {
                    let chord = crate::keys::chord_of_keystroke(&event.keystroke, cx)?;
                    chosen_by(&items, &chord).map(Some)
                };
                let Some(intent) = keyed(event, &items, highlighted, sub).or_else(shown) else {
                    return;
                };
                // A key of the menu goes no further, whatever it did.
                cx.stop_propagation();
                if let Some(intent) = intent {
                    tell(intent, window, cx);
                }
            }
        };

        let mut panel = MenuPanel::new("context-menu-panel").highlighted(self.highlighted);
        let mut action = 0;
        for (at, group) in self.groups.iter().enumerate() {
            if at > 0 {
                panel = panel.separator();
            }
            for item in group {
                let mut row = line(item);
                if let Some(groups) = &item.sub_menu {
                    let shown = self.sub.filter(|sub| sub.of == action).map(|sub| {
                        let of = sub.of;
                        let point = intent(&self.on_intent);
                        let choose = intent(&self.on_intent);
                        let leave = intent(&self.on_intent);
                        let measured = sub_bounds.clone();
                        div()
                            .id("context-sub-menu")
                            .relative()
                            .on_hover(move |hovered, window, cx| {
                                if !*hovered {
                                    leave(Intent::PointInSubMenu(None), window, cx);
                                }
                            })
                            .child(
                                panel_of("context-sub-menu-panel", groups)
                                    .highlighted(sub.highlighted)
                                    .on_point(move |line, window, cx| {
                                        point(Intent::PointInSubMenu(Some(line)), window, cx)
                                    })
                                    .on_choose(move |line, window, cx| {
                                        choose(Intent::ChooseInSubMenu { of, line }, window, cx)
                                    }),
                            )
                            .child(
                                canvas(
                                    move |bounds, _, _| measured.set(Some(bounds)),
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .inset_0(),
                            )
                    });
                    row = row.opens(shown);
                }
                panel = panel.item(row);
                action += 1;
            }
        }
        let point = intent(&self.on_intent);
        let choose = intent(&self.on_intent);
        let leave = intent(&self.on_intent);
        let dismiss = intent(&self.on_intent);
        div()
            .id("context-menu")
            .when_some(self.focus, |menu, focus| {
                menu.track_focus(&focus).on_key_down(on_key)
            })
            // The highlight leaves with the pointer.
            .on_hover(move |hovered, window, cx| {
                if !*hovered {
                    leave(Intent::PointInMenu(None), window, cx);
                }
            })
            .when(open, |menu| {
                menu.on_mouse_down_out(move |event, window, cx| {
                    let in_sub_menu = sub_bounds
                        .get()
                        .is_some_and(|bounds| bounds.contains(&event.position));
                    if !in_sub_menu {
                        dismiss(Intent::DismissMenu, window, cx)
                    }
                })
                // The menu's button on the menu is the menu's, not that of
                // what lies under it: see [`asked_under`]. Heard as that
                // is, and first, the menu being drawn last.
                .child(
                    canvas(
                        |_, _, _| (),
                        |bounds, _, window, _| {
                            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                                if phase == DispatchPhase::Bubble
                                    && event.button == MouseButton::Right
                                    && bounds.contains(&event.position)
                                {
                                    cx.stop_propagation();
                                }
                            });
                            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                                if phase == DispatchPhase::Bubble
                                    && event.button == MouseButton::Right
                                    && bounds.contains(&event.position)
                                {
                                    cx.stop_propagation();
                                }
                            });
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
            })
            .child(
                panel
                    .on_point(move |action, window, cx| {
                        point(Intent::PointInMenu(Some(action)), window, cx)
                    })
                    .on_choose(move |action, window, cx| {
                        choose(Intent::ChooseInMenu(action), window, cx)
                    }),
            )
    }
}

/// Has `place` ask for its menu with the pointer's other button, at the
/// moment the system's own places do: see [`ASKED_ON_PRESS`]. `on_ask` is
/// told where the pointer was. `under_menu` says that a menu is open, which
/// the place then asks through: see [`asked_under`].
pub fn asking<E: InteractiveElement + ParentElement>(
    place: E,
    under_menu: bool,
    on_ask: impl Fn(Point<Pixels>, &mut Window, &mut App) + Clone + 'static,
) -> E {
    let on_press = on_ask.clone();
    let on_release = on_ask.clone();
    let place = place.on_mouse_down(MouseButton::Right, move |event, window, cx| {
        // The menu takes the keys: the press gives them to nothing that
        // lies under the place.
        window.prevent_default();
        if ASKED_ON_PRESS {
            on_press(event.position, window, cx);
        }
    });
    let place = if ASKED_ON_PRESS {
        place
    } else {
        place.on_mouse_up(MouseButton::Right, move |event, window, cx| {
            on_release(event.position, window, cx)
        })
    };
    place.children(asked_under(under_menu, on_ask))
}

/// Has a place that has a menu of its own hear the menu's button while a
/// menu is open, to be laid over that place by what draws it.
///
/// An open menu keeps what is under it from the pointer, so that nothing
/// lights up behind it, and a press beside it closes it. The menu's button
/// on another place that has a menu is more than that: it asks for that
/// menu, and gets it in one press, as menus do everywhere. `on_ask` is
/// told where the pointer was. Nothing when no menu is open: the place then
/// hears the button itself.
fn asked_under(
    open: bool,
    on_ask: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static,
) -> Option<impl IntoElement> {
    open.then(|| {
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // No more of the place than is seen: a row scrolled out of
                // its list is not under the pointer.
                let seen = bounds.intersect(&window.content_mask().bounds);
                // After the menu heard of a press beside it, and closed.
                if ASKED_ON_PRESS {
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Right
                            && seen.contains(&event.position)
                        {
                            window.prevent_default();
                            on_ask(event.position, window, cx);
                        }
                    });
                } else {
                    // The button comes up before the window is drawn without
                    // the menu that its going down closed: the place itself
                    // is still kept from the pointer.
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Right
                            && seen.contains(&event.position)
                        {
                            on_ask(event.position, window, cx);
                        }
                    });
                }
            },
        )
        .absolute()
        .inset_0()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_step_over_what_cannot_be_taken_and_around_the_ends() {
        let item = |enabled| Item::new("", Action::CloseTab).enabled(enabled);
        let items = [item(false), item(true), item(false), item(true)];
        let items: Vec<&Item> = items.iter().collect();
        assert_eq!(step(&items, None, true), Some(1));
        assert_eq!(step(&items, None, false), Some(3));
        assert_eq!(step(&items, Some(1), true), Some(3));
        assert_eq!(step(&items, Some(3), true), Some(1));
        assert_eq!(step(&items, Some(1), false), Some(3));
        let none = [item(false)];
        assert_eq!(step(&none.iter().collect::<Vec<_>>(), None, true), None);
    }

    #[test]
    fn the_keys_of_a_menu_are_told_from_the_others() {
        let item = |label: &'static str| Item::new(label, Action::CloseTab);
        let items = [item("Reload"), item("Close")];
        let items: Vec<&Item> = items.iter().collect();
        let keyed = |name: &'static str, highlighted| keyed(&key(name), &items, highlighted, None);
        assert_eq!(
            keyed("down", None),
            Some(Some(Intent::PointInMenu(Some(0))))
        );
        assert_eq!(keyed("end", None), Some(Some(Intent::PointInMenu(Some(1)))));
        assert_eq!(keyed("c", None), Some(Some(Intent::PointInMenu(Some(1)))));
        assert_eq!(keyed("enter", Some(1)), Some(Some(Intent::ChooseInMenu(1))));
        assert_eq!(keyed("escape", None), Some(Some(Intent::DismissMenu)));
        // The menu's, with nothing to do: Enter on no action, a letter that
        // starts none.
        assert_eq!(keyed("enter", None), Some(None));
        assert_eq!(keyed("x", None), Some(None));
        // Not the menu's: an arrow that means nothing in it, a chord.
        assert_eq!(keyed("left", None), None);
        assert_eq!(keyed("ctrl-c", None), None);
    }

    fn key(name: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse(name).expect("a key"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn the_right_arrow_opens_a_sub_menu_and_the_left_one_closes_it() {
        let items = [
            Item::new("Copy address", Action::CloseTab),
            Item::sub_menu(
                "Move to",
                vec![vec![
                    Item::new("Work", Action::CloseTab),
                    Item::new("Play", Action::CloseTab),
                ]],
            ),
        ];
        let items: Vec<&Item> = items.iter().collect();
        let closed = |name: &'static str, highlighted| keyed(&key(name), &items, highlighted, None);
        assert_eq!(
            closed("right", Some(1)),
            Some(Some(Intent::ChooseInMenu(1)))
        );
        // On an action with no sub-menu, the arrow does nothing.
        assert_eq!(closed("right", Some(0)), Some(None));
        let open = |name: &'static str, highlighted| {
            let sub = OpenSubMenu { of: 1, highlighted };
            keyed(&key(name), &items, Some(1), Some(sub))
        };
        assert_eq!(
            open("down", Some(0)),
            Some(Some(Intent::PointInSubMenu(Some(1))))
        );
        assert_eq!(open("p", None), Some(Some(Intent::PointInSubMenu(Some(1)))));
        assert_eq!(
            open("enter", Some(1)),
            Some(Some(Intent::ChooseInSubMenu { of: 1, line: 1 }))
        );
        assert_eq!(open("left", Some(0)), Some(Some(Intent::CloseSubMenu)));
        assert_eq!(open("escape", Some(0)), Some(Some(Intent::CloseSubMenu)));
    }

    #[test]
    fn the_keys_an_action_shows_take_it_while_the_menu_is_open() {
        let chord = |written: &str| written.parse::<Chord>().expect("a chord");
        let items = [
            Item::new("Copy", Action::CloseTab).keys(Some(chord("ctrl-c"))),
            Item::new("Paste", Action::CloseTab)
                .keys(Some(chord("ctrl-v")))
                .enabled(false),
            Item::sub_menu(
                "Move to",
                vec![vec![
                    Item::new("Work", Action::CloseTab),
                    Item::new("New window", Action::CloseTab).keys(Some(chord("ctrl-n"))),
                ]],
            ),
        ];
        let items: Vec<&Item> = items.iter().collect();
        assert_eq!(
            chosen_by(&items, &chord("ctrl-c")),
            Some(Intent::ChooseInMenu(0))
        );
        // Not what cannot be taken now, nor keys no action shows.
        assert_eq!(chosen_by(&items, &chord("ctrl-v")), None);
        assert_eq!(chosen_by(&items, &chord("ctrl-x")), None);
        // An action of a sub-menu, closed.
        assert_eq!(
            chosen_by(&items, &chord("ctrl-n")),
            Some(Intent::ChooseInSubMenu { of: 2, line: 1 })
        );
    }

    #[test]
    fn every_action_of_a_menu_is_gone_through_its_sub_menus_too() {
        let mut groups = vec![vec![
            Item::new("Copy", Action::CloseTab),
            Item::sub_menu("Move to", vec![vec![Item::new("Work", Action::CloseTab)]]),
        ]];
        let mut seen = Vec::new();
        each_item(&mut groups, |item| seen.push(item.label.to_string()));
        assert_eq!(seen, ["Copy", "Move to", "Work"]);
    }

    #[test]
    fn a_sub_menu_can_be_opened_when_one_of_its_actions_can_be_taken() {
        let item = |enabled| Item::new("", Action::CloseTab).enabled(enabled);
        assert!(Item::sub_menu("Move to", vec![vec![item(false), item(true)]]).enabled);
        assert!(!Item::sub_menu("Move to", vec![vec![item(false)]]).enabled);
    }

    #[test]
    fn a_menu_asked_for_with_the_keys_starts_on_its_first_action_that_can_be_taken() {
        let item = |enabled| Item::new("", Action::CloseTab).enabled(enabled);
        assert_eq!(
            first(&[vec![item(false)], vec![item(true), item(true)]]),
            Some(1)
        );
        assert_eq!(first(&[vec![item(false)]]), None);
    }

    #[test]
    fn a_letter_goes_to_the_next_action_that_starts_with_it() {
        let item =
            |label: &'static str, enabled| Item::new(label, Action::CloseTab).enabled(enabled);
        let items = [
            item("Reload", true),
            item("Copy address", true),
            item("Cut", false),
            item("Close", true),
            item("Close other tabs", true),
        ];
        let items: Vec<&Item> = items.iter().collect();
        // In either case, and past what cannot be taken.
        assert_eq!(typed(&items, None, 'c'), Some(1));
        assert_eq!(typed(&items, Some(1), 'C'), Some(3));
        assert_eq!(typed(&items, Some(3), 'c'), Some(4));
        // Around the end, and back to the one it is on when it is the only one.
        assert_eq!(typed(&items, Some(4), 'c'), Some(1));
        assert_eq!(typed(&items, Some(0), 'r'), Some(0));
        assert_eq!(typed(&items, Some(0), 'x'), None);
    }
}
