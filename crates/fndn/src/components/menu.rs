//! menu — a raised list of actions.
//!
//! This is the menu's panel: fndn's popup surface, an option row for each
//! action with the keys that do the same at its end, a rule between groups,
//! and the one highlight the rows share. A context menu is this panel
//! opened where the pointer is.
//!
//! The panel keeps nothing. Its caller places it, says which action the
//! highlight is on, and hears which one the pointer is on and which one was
//! chosen: actions are counted from 0 in the order they were added, rules
//! left out. An action that cannot be taken now is shown faint, and is
//! neither pointed at nor chosen.
//!
//! An action may be one of a set of which one is chosen: its row leads with
//! the radio-group's control, filled for the one chosen. The menu opens and
//! closes on a choice, so the control does not move while it shows.
//!
//! The panel grows with its rows and does not scroll: a menu is short.
//!
//! [`Menu`] is the whole of fndn's menu: a button that opens the panel
//! under it, as the popup does, and closes it on a choice or a press
//! anywhere else.
//!
//! The keys of an open menu are those of fndn's menu (Zag's menu machine):
//! the arrows move the highlight over the actions that can be taken, around
//! the ends, Home and End go to the first and the last of them, a letter to
//! the next one whose label starts with it, Enter or Space takes the one
//! highlighted, and Escape closes the menu. [`menu_key`] says what a key
//! does, for a menu whose keys its caller holds.

use crate::{
    ActiveTheme as _, Button, Elevated as _, GlideList, Icon, IconName, Kbd, KbdVariant, OptionRow,
    elevation,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, SharedString, Styled as _, Window, anchored, deferred, div,
    point, prelude::FluentBuilder as _, px, relative,
};
use std::{rc::Rc, sync::Arc};

type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// What a key does to an open menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    /// The highlight goes to this action, or to none.
    Point(Option<usize>),
    /// This action is taken.
    Choose(usize),
    /// The menu closes.
    Dismiss,
}

/// The action after `from` that can be taken, going `forward` or back,
/// and around the ends; from nowhere, the first, or the last going back.
/// `actions` are the menu's labels, each with whether it can be taken.
pub fn step(actions: &[(&str, bool)], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = actions.len();
    let order: Vec<usize> = match (from, forward) {
        (Some(from), true) => (1..=count).map(|by| (from + by) % count).collect(),
        (Some(from), false) => (1..=count)
            .map(|by| (from + count - by % count) % count)
            .collect(),
        (None, true) => (0..count).collect(),
        (None, false) => (0..count).rev().collect(),
    };
    order.into_iter().find(|at| actions[*at].1)
}

/// The action a letter typed in a menu goes to: the next one after `from`
/// that can be taken and whose label starts with it, around the ends.
/// `None` when no action does: the highlight stays where it is.
pub fn typed(actions: &[(&str, bool)], from: Option<usize>, letter: char) -> Option<usize> {
    let count = actions.len();
    let after = from.map_or(0, |from| from + 1);
    let starts = |label: &str| {
        let first = label.chars().next();
        first.is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
    };
    (0..count)
        .map(|by| (after + by) % count)
        .find(|at| actions[*at].1 && starts(actions[*at].0))
}

/// The letter a key types into a menu, if it types one alone.
fn letter_of(event: &KeyDownEvent) -> Option<char> {
    let keystroke = &event.keystroke;
    let modifiers = keystroke.modifiers;
    if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
        return None;
    }
    let mut typed = keystroke.key.chars();
    match (typed.next(), typed.next()) {
        (Some(letter), None) if letter.is_alphanumeric() => Some(letter),
        _ => None,
    }
}

/// What a key does to an open menu whose highlight is on `highlighted`.
/// `None` for a key that is not the menu's; `Some(None)` for one of the
/// menu's that has nothing to do: Enter with the highlight nowhere, a
/// letter no action starts with.
pub fn menu_key(
    event: &KeyDownEvent,
    actions: &[(&str, bool)],
    highlighted: Option<usize>,
) -> Option<Option<MenuKey>> {
    let key = match event.keystroke.key.as_str() {
        "down" => MenuKey::Point(step(actions, highlighted, true)),
        "up" => MenuKey::Point(step(actions, highlighted, false)),
        "home" => MenuKey::Point(step(actions, None, true)),
        "end" => MenuKey::Point(step(actions, None, false)),
        "enter" | "space" => return Some(highlighted.map(MenuKey::Choose)),
        "escape" => MenuKey::Dismiss,
        _ => {
            let to = typed(actions, highlighted, letter_of(event)?);
            return Some(to.map(|to| MenuKey::Point(Some(to))));
        }
    };
    Some(Some(key))
}

/// One action of a menu.
pub struct MenuItem {
    label: SharedString,
    keys: Option<SharedString>,
    disabled: bool,
    /// One of a set of which one is chosen, and whether it is the one.
    radio: Option<bool>,
    icon: Option<IconName>,
    danger: bool,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            keys: None,
            disabled: false,
            radio: None,
            icon: None,
            danger: false,
        }
    }

    /// An icon before the label. Give one to every action of a menu or to
    /// none, so that the labels line up.
    pub fn icon(mut self, icon: Option<IconName>) -> Self {
        self.icon = icon;
        self
    }

    /// The action destroys something: it is drawn in the red.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// Makes the action one of a set of which one is chosen: `chosen` says
    /// whether it is the one.
    pub fn radio(mut self, chosen: bool) -> Self {
        self.radio = Some(chosen);
        self
    }

    /// The keys that do the same, shown as a key hint at the row's end.
    pub fn keys(mut self, keys: Option<impl Into<SharedString>>) -> Self {
        self.keys = keys.map(Into::into);
        self
    }

    /// The action cannot be taken now.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

enum Entry {
    Item(MenuItem),
    Separator,
}

#[derive(IntoElement)]
pub struct MenuPanel {
    id: ElementId,
    entries: Vec<Entry>,
    highlighted: Option<usize>,
    on_point: Option<RowHandler>,
    on_choose: Option<RowHandler>,
}

impl MenuPanel {
    /// Whether a menu is asked for as the pointer's other button goes down,
    /// rather than as it comes up. Each system has its way, which its users'
    /// hands know: Windows asks on the way up, the others on the way down.
    pub const ASKED_ON_PRESS: bool = !cfg!(target_os = "windows");

    /// The least and the most room a menu takes across.
    pub const MIN_WIDTH: f32 = 160.;
    pub const MAX_WIDTH: f32 = 320.;

    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            entries: Vec::new(),
            highlighted: None,
            on_point: None,
            on_choose: None,
        }
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(Entry::Item(item));
        self
    }

    /// A rule between the actions before it and those after it. One that
    /// would start or end the menu, or follow another, is not drawn.
    pub fn separator(mut self) -> Self {
        self.entries.push(Entry::Separator);
        self
    }

    /// The action the highlight is on.
    pub fn highlighted(mut self, action: Option<usize>) -> Self {
        self.highlighted = action;
        self
    }

    /// Called with an action when the pointer comes onto it.
    pub fn on_point(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_point = Some(Rc::new(handler));
        self
    }

    /// Called with the action that was pressed.
    pub fn on_choose(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for MenuPanel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());

        let mut list = GlideList::new(part("actions"), px(OptionRow::HEIGHT_MD))
            .radius(px(OptionRow::RADIUS))
            // A rule runs to the panel's edges, through its padding.
            .rule_bleed(px(tokens::SPACE_1))
            .highlighted(self.highlighted);
        if let Some(on_point) = self.on_point {
            list = list.on_point(move |action, window, cx| on_point(action, window, cx));
        }
        let mut action = 0;
        let mut rule_due = false;
        for entry in self.entries {
            let item = match entry {
                Entry::Separator => {
                    rule_due = action > 0;
                    continue;
                }
                Entry::Item(item) => item,
            };
            if std::mem::take(&mut rule_due) {
                list = list.rule();
            }
            let on_choose = self.on_choose.clone().filter(|_| !item.disabled);
            let row = OptionRow::new(("action", action), item.label)
                .height(OptionRow::HEIGHT_MD)
                .disabled(item.disabled)
                .danger(item.danger)
                .when_some(item.radio, |row, chosen| {
                    row.leading(radio_control(chosen, cx))
                })
                .when_some(item.icon, |row, icon| {
                    let ink = if item.danger {
                        colors.red
                    } else {
                        colors.ink_3
                    };
                    row.leading(Icon::new(icon).size(px(14.)).color(ink))
                })
                .when_some(item.keys, |row, keys| {
                    row.meta(Kbd::new(keys).variant(KbdVariant::Plain))
                })
                .when_some(on_choose, |row, on_choose| {
                    row.on_click(move |_, window, cx| on_choose(action, window, cx))
                });
            list = if item.disabled {
                list.row_unpointed(("action-slot", action), row)
            } else {
                list.row(("action-slot", action), row)
            };
            action += 1;
        }

        div()
            .id(self.id)
            // A press in the menu is not one in what is under it.
            .occlude()
            .min_w(px(Self::MIN_WIDTH))
            .max_w(px(Self::MAX_WIDTH))
            .p(px(tokens::SPACE_1))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .child(list)
            .elevated_around(px(tokens::RADIUS_CARD), elevation(shadows.raised))
    }
}

/// The radio-group's control, as a menu's radio option leads with it: a
/// 16px round with a hairline ring, or, chosen, an ink ring 5px wide around
/// a centre of the ink's opposite.
fn radio_control(chosen: bool, cx: &App) -> gpui::Div {
    /// The control's side.
    const SIDE: f32 = 16.;
    /// The ring of a control that is not chosen.
    const HAIRLINE: f32 = 1.5;
    /// The ring of the chosen control, which leaves this centre.
    const RING: f32 = 5.;
    let colors = cx.theme().colors();
    let control = div()
        .flex_none()
        .size(px(SIDE))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center();
    if chosen {
        control.bg(colors.ink).child(
            div()
                .size(px(SIDE - 2. * RING))
                .rounded_full()
                .bg(colors.on_ink),
        )
    } else {
        control
            .border(px(HAIRLINE))
            .border_color(colors.line_strong)
    }
}

/// The room between a menu's button and its panel.
const GAP: f32 = 4.;

type ChooseHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// fndn's menu: a button, and the panel of actions it opens under it.
///
/// The panel comes as fndn's popup does, with a fade from its button, and
/// leaves with a shorter one. A choice closes it, and so does a press
/// anywhere else. The highlight follows the pointer from row to row, and
/// the keys (see the module): the open panel has them, and gives them back
/// to its button as it closes. The button, while it has them, opens the
/// panel with Enter, Space or Down on its first action, Up on its last.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    trigger: Button,
    items: Vec<Entry>,
    on_choose: Option<ChooseHandler>,
}

impl Menu {
    /// A menu opened by `trigger`, which is given its click and is drawn
    /// open while the menu is.
    pub fn new(id: impl Into<ElementId>, trigger: Button) -> Self {
        Self {
            id: id.into(),
            trigger,
            items: Vec::new(),
            on_choose: None,
        }
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.items.push(Entry::Item(item));
        self
    }

    /// A rule between the actions before it and those after it.
    pub fn separator(mut self) -> Self {
        self.items.push(Entry::Separator);
        self
    }

    /// Called with the action chosen, counted as [`MenuPanel`] counts them.
    pub fn on_choose(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let open = window.use_keyed_state(part("open"), cx, |_, _| false);
        let pointed = window.use_keyed_state(part("pointed"), cx, |_, _| None::<usize>);
        // What has the keys: the button, and the panel while it is open.
        let focus = window.use_keyed_state(part("focus"), cx, |_, cx| {
            (cx.focus_handle().tab_stop(true), cx.focus_handle())
        });
        let (button_focus, panel_focus): (FocusHandle, FocusHandle) = focus.read(cx).clone();
        let is_open = *open.read(cx);
        let actions: Rc<Vec<(SharedString, bool)>> = Rc::new(
            self.items
                .iter()
                .filter_map(|entry| match entry {
                    Entry::Item(item) => Some((item.label.clone(), !item.disabled)),
                    Entry::Separator => None,
                })
                .collect(),
        );
        // Opens the panel with the highlight on `highlighted`, and gives it
        // the keys; or closes it, and gives them back to the button when
        // `refocus`.
        let set_open = {
            let (pointed, button_focus, panel_focus) =
                (pointed.clone(), button_focus.clone(), panel_focus.clone());
            move |to: bool, highlighted: Option<usize>, refocus: bool| {
                let (open, pointed) = (open.clone(), pointed.clone());
                let (button_focus, panel_focus) = (button_focus.clone(), panel_focus.clone());
                move |window: &mut Window, cx: &mut App| {
                    pointed.update(cx, |pointed, _| *pointed = highlighted);
                    open.update(cx, |open, cx| {
                        *open = to;
                        cx.notify();
                    });
                    if to {
                        window.focus(&panel_focus, cx);
                    } else if refocus {
                        window.focus(&button_focus, cx);
                    }
                }
            }
        };
        let shown = motion::follow(
            part("shown"),
            if is_open { 1. } else { 0. },
            if is_open {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );

        // The button wears the focus ring when the keys came to it from
        // the keyboard, as the panel closed.
        let ring = !is_open && button_focus.is_focused(window) && window.last_input_was_keyboard();
        let trigger = self
            .trigger
            .open(is_open)
            .focused(ring)
            .keys(&button_focus)
            .on_click({
                let toggle = set_open(!is_open, None, false);
                move |_, window, cx| toggle(window, cx)
            });
        let button_keys = {
            let (set_open, actions) = (set_open.clone(), actions.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let held = event.keystroke.modifiers;
                if is_open || held.control || held.alt || held.platform || held.shift {
                    return;
                }
                let actions: Vec<(&str, bool)> = actions
                    .iter()
                    .map(|(label, enabled)| (label.as_ref(), *enabled))
                    .collect();
                let highlighted = match event.keystroke.key.as_str() {
                    "enter" | "space" | "down" => step(&actions, None, true),
                    "up" => step(&actions, None, false),
                    _ => return,
                };
                cx.stop_propagation();
                set_open(true, highlighted, false)(window, cx);
            }
        };

        let panel = (shown > 0.).then(|| {
            let close = set_open(false, None, false);
            let close_back = set_open(false, None, true);
            let panel_keys = {
                let (pointed, actions) = (pointed.clone(), actions.clone());
                let (close_back, on_choose) = (close_back.clone(), self.on_choose.clone());
                move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                    if !is_open {
                        return;
                    }
                    let actions: Vec<(&str, bool)> = actions
                        .iter()
                        .map(|(label, enabled)| (label.as_ref(), *enabled))
                        .collect();
                    let Some(key) = menu_key(event, &actions, *pointed.read(cx)) else {
                        return;
                    };
                    // A key of the menu goes no further, whatever it did.
                    cx.stop_propagation();
                    match key {
                        Some(MenuKey::Point(to)) => pointed.update(cx, |pointed, cx| {
                            *pointed = to;
                            cx.notify();
                        }),
                        Some(MenuKey::Choose(action)) => {
                            close_back(window, cx);
                            if let Some(on_choose) = &on_choose {
                                on_choose(action, window, cx);
                            }
                        }
                        Some(MenuKey::Dismiss) => close_back(window, cx),
                        None => {}
                    }
                }
            };
            let mut panel = MenuPanel::new(part("panel"))
                .highlighted(*pointed.read(cx))
                .on_point({
                    let pointed = pointed.clone();
                    move |action, _, cx| {
                        pointed.update(cx, |pointed, cx| {
                            *pointed = Some(action);
                            cx.notify();
                        })
                    }
                })
                .on_choose({
                    let (close, on_choose) = (close_back.clone(), self.on_choose.clone());
                    move |action, window, cx| {
                        close(window, cx);
                        if let Some(on_choose) = &on_choose {
                            on_choose(action, window, cx);
                        }
                    }
                });
            panel.entries = self.items;
            // Drawn after everything else, so over it, and kept inside the
            // window: a menu near the bottom edge opens upward.
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.))
                    .offset(point(px(0.), px(GAP) - motion::popup_shift(shown, cx)))
                    .child(
                        div()
                            .id(part("keys"))
                            .opacity(shown)
                            .track_focus(&panel_focus)
                            .on_key_down(panel_keys)
                            .when(is_open, |panel| {
                                panel.on_mouse_down_out(move |_, window, cx| close(window, cx))
                            })
                            .child(panel),
                    ),
            )
            .with_priority(1)
        });

        div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            // The button has the keys: those it makes nothing of come here.
            .on_key_down(button_keys)
            .child(trigger)
            .when_some(panel, |menu, panel| {
                menu.child(div().absolute().left_0().top(relative(1.)).child(panel))
            })
    }
}
