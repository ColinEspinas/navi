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

use crate::{
    ActiveTheme as _, Button, Elevated as _, GlideList, Icon, IconName, Kbd, KbdVariant, OptionRow,
    elevation,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, anchored, deferred, div, point, prelude::FluentBuilder as _,
    px, relative,
};
use std::{rc::Rc, sync::Arc};

type RowHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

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
/// anywhere else. The highlight follows the pointer from row to row.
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
        let is_open = *open.read(cx);
        let set_open = {
            let pointed = pointed.clone();
            move |to: bool| {
                let (open, pointed) = (open.clone(), pointed.clone());
                move |_: &mut Window, cx: &mut App| {
                    pointed.update(cx, |pointed, _| *pointed = None);
                    open.update(cx, |open, cx| {
                        *open = to;
                        cx.notify();
                    })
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

        let trigger = self.trigger.open(is_open).on_click({
            let toggle = set_open(!is_open);
            move |_, window, cx| toggle(window, cx)
        });

        let panel = (shown > 0.).then(|| {
            let close = set_open(false);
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
                    let (close, on_choose) = (close.clone(), self.on_choose.clone());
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
                            .opacity(shown)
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
            .child(trigger)
            .when_some(panel, |menu, panel| {
                menu.child(div().absolute().left_0().top(relative(1.)).child(panel))
            })
    }
}
