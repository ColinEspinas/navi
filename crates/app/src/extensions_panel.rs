//! The extensions: a button among the window's tools, beside the buttons
//! that go back and forward, and the panel that drops from it with the
//! extensions the user added.
//!
//! The panel is the popover of [`crate::list_popover`], as the downloads'
//! is: a header, a glide list of option rows, and the footer. Each row has
//! an extension's icon and name, and a few words when it is off or may
//! change the privacy settings; the icon of one that is off is faint.
//! Choosing one shows what it shows when its button is pressed, its popup,
//! in the same popover, edge to edge; one with no popup opens its settings
//! in a tab. In the footer, Chrome's page of the extensions, where they are
//! added, turned off and removed.
//!
//! What each button shows is the extension's to say, as in Chrome: the icon
//! it sets for the tab in view or for every tab, a badge of a few
//! characters, a title for its tooltip, and whether it is on there (off, it
//! is drawn faint). The window reads it for the page in view and again when
//! the engine says it changed (see [`Extensions::actions_to_read`]); a CEF
//! that cannot tell leaves the icons of the manifests.
//!
//! Each row has a pin too. A pinned extension has a button of its own
//! beside the button of the extensions, with its icon, in the order the
//! user pinned them, kept with the settings: pressing it shows its popup
//! in the popover, dropped from that button. The sidebar has the room of
//! a few of them at most: the others are in the panel all the same.
//!
//! In a private window only the extensions allowed in private windows are
//! listed: the others do not run there.

use crate::{
    list_popover, navigation,
    shell::{Intent, IntentHandler},
    tab_face::tool,
};
use browser_core::Command;
use engine::{Extension, ExtensionAction, PageId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, OptionRow, Popover, Shape,
    tokens,
};
use gpui::{
    AnyElement, App, Bounds, ElementId, FontWeight, Image, ImageFormat, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Pixels, RenderOnce, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div, img,
    prelude::FluentBuilder as _, px, relative,
};
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// The popover's id, for the list and for a popup alike.
const PANEL: &str = "extensions-panel";
/// An extension's icon, in the row's leading cell.
const ICON: f32 = 16.;
/// How much of its icon an extension that is off shows: as much as fndn's
/// controls that cannot be used.
const OFF: f32 = 0.5;
/// The badge over an extension's icon: as tall as fndn's smallest type
/// leaves room for, its text in a size a few characters fit at.
const BADGE: f32 = 12.;
const BADGE_TEXT: f32 = 9.;
/// The corners of a popup: the popover's own.
pub const POPUP_RADIUS: f32 = tokens::RADIUS_CARD;

/// Tells where an extension's popup goes in the window.
pub type PopupBoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// What an extension's button shows on the page in view, as the engine
/// last told it.
#[derive(Clone, Debug)]
pub struct Shown {
    title: SharedString,
    badge: SharedString,
    badge_color: Option<Rgba>,
    badge_text_color: Option<Rgba>,
    enabled: bool,
    /// The PNG the engine gave, and the image made of it: one the same
    /// as before is not made again.
    icon: Option<(Arc<Vec<u8>>, Arc<Image>)>,
}

/// A colour of the engine's, as ARGB, as GPUI has colours.
fn color_of(argb: u32) -> Rgba {
    gpui::rgba(argb.rotate_left(8))
}

/// What the shell keeps of the extensions of its window.
#[derive(Default)]
pub struct Extensions {
    /// The extensions the user added, as the engine last told them.
    listed: Vec<Extension>,
    /// What their buttons show on the page in view, by id.
    shown: HashMap<String, Shown>,
    /// The page and the scale what they show was last read for.
    read_for: Option<(Option<PageId>, f32)>,
    /// What they show may have changed since.
    stale: bool,
    /// The panel is open.
    open: bool,
    /// The extension whose popup the panel shows, and the size its
    /// document asked for, once it did.
    popup: Option<(String, Option<(f32, f32)>)>,
    /// Where the window was when the panel opened.
    window_at: Option<Bounds<Pixels>>,
    /// The pinned extension whose button the panel drops from, by id: the
    /// button of the extensions when none.
    anchor: Option<String>,
}

impl Extensions {
    pub fn set_listed(&mut self, listed: Vec<Extension>) {
        self.listed = listed;
        self.stale = true;
    }

    /// What an extension's button shows may have changed, on some page.
    pub fn actions_changed(&mut self) {
        self.stale = true;
    }

    /// The extensions whose buttons' looks are to be read for `page`, the
    /// page in view, at `scale`: all those on, when the page or the scale
    /// is another than they were read for, or they may have changed since.
    /// None when what is shown is up to date.
    pub fn actions_to_read(&mut self, page: Option<PageId>, scale: f32) -> Option<Vec<String>> {
        let read_for = Some((page, scale));
        if !self.stale && self.read_for == read_for {
            return None;
        }
        self.stale = false;
        self.read_for = read_for;
        Some(
            self.listed
                .iter()
                .filter(|extension| extension.enabled)
                .map(|extension| extension.id.clone())
                .collect(),
        )
    }

    /// Takes in what the buttons show, as the engine read it: an
    /// extension it said nothing of shows its manifest's icon.
    pub fn take_actions(&mut self, actions: Vec<(String, ExtensionAction)>) {
        let mut before = std::mem::take(&mut self.shown);
        for (id, action) in actions {
            let kept = before.remove(&id).and_then(|shown| shown.icon);
            let icon = action.icon.map(|png| match kept {
                Some((same, image)) if same == png => (same, image),
                _ => {
                    let image = Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec()));
                    (png, image)
                }
            });
            let shown = Shown {
                title: action.title.into(),
                badge: action.badge.into(),
                badge_color: action.badge_color.map(color_of),
                badge_text_color: action.badge_text_color.map(color_of),
                enabled: action.enabled,
                icon,
            };
            self.shown.insert(id, shown);
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the panel is open on the list, which has the keys. A popup
    /// in it is a page of the extension's, which takes them itself.
    pub fn lists(&self) -> bool {
        self.open && self.popup.is_none()
    }

    /// Opens the panel on the list, in a window that is at `window_at`.
    pub fn open(&mut self, window_at: Bounds<Pixels>) {
        self.open = true;
        self.popup = None;
        self.window_at = Some(window_at);
        self.anchor = None;
    }

    /// Opens the panel from the button of the pinned extension of `id`, to
    /// show what it shows, in a window that is at `window_at`.
    pub fn open_pinned(&mut self, id: &str, window_at: Bounds<Pixels>) {
        self.open(window_at);
        self.anchor = Some(id.to_string());
    }

    /// Whether the panel is open from the button of the pinned extension
    /// of `id`.
    pub fn opened_from(&self, id: &str) -> bool {
        self.open && self.anchor.as_deref() == Some(id)
    }

    /// Whether the panel is open and its window is no longer where it was
    /// when it opened: the popup in it, a window of its own, would stay
    /// behind.
    pub fn moved(&self, window_at: Bounds<Pixels>) -> bool {
        self.open && self.window_at.is_some_and(|at| at != window_at)
    }

    /// Closes the panel. Says whether it showed a popup, which is then to
    /// be closed too.
    #[must_use]
    pub fn close(&mut self) -> bool {
        self.open = false;
        self.anchor = None;
        self.popup.take().is_some()
    }

    /// The extension of `id`, as the panel lists it.
    pub fn get(&self, id: &str) -> Option<&Extension> {
        self.listed.iter().find(|extension| extension.id == id)
    }

    /// The panel shows the popup of the extension of `id` from now on.
    pub fn show_popup(&mut self, id: &str) {
        self.open = true;
        self.popup = Some((id.to_string(), None));
    }

    /// The popup's document asked for this size.
    pub fn popup_sized(&mut self, width: u32, height: u32) {
        if let Some((_, size)) = &mut self.popup {
            *size = Some((width as f32, height as f32));
        }
    }

    /// The popup closed by itself: the panel goes with it.
    pub fn popup_closed(&mut self) {
        if self.popup.take().is_some() {
            self.open = false;
            self.anchor = None;
        }
    }

    /// The extensions to list in a window, private or not.
    fn in_window(&self, private: bool) -> Vec<Extension> {
        self.listed
            .iter()
            .filter(|extension| !private || extension.in_private)
            .cloned()
            .collect()
    }
}

/// What a row says under an extension's name.
fn described(extension: &Extension) -> Option<&'static str> {
    if !extension.enabled {
        Some("Off")
    } else if !extension.overrides.is_empty() {
        Some("Overrides privacy")
    } else if extension.changes_privacy {
        Some("Can change privacy")
    } else {
        None
    }
}

#[derive(IntoElement)]
pub struct ExtensionsButton {
    open: bool,
    rows: Vec<Extension>,
    /// The ids of the pinned extensions, in their order.
    pinned: Vec<String>,
    /// The pinned extension whose button the panel drops from.
    anchor: Option<String>,
    /// How many pinned extensions have a button: as many as there is room for.
    room: usize,
    /// What their buttons show on the page in view, by id.
    shown: HashMap<String, Shown>,
    /// The room between the buttons: that between the tools around them.
    gap: f32,
    /// The size of the popup shown, while one is.
    popup: Option<Option<(f32, f32)>>,
    /// The panel lines up with the button's end rather than its start: the
    /// button is near the window's end.
    end: bool,
    opacity: f32,
    on_intent: IntentHandler,
    on_popup_bounds: PopupBoundsHandler,
}

impl ExtensionsButton {
    pub fn new(
        extensions: &Extensions,
        pinned: &[String],
        private: bool,
        on_intent: IntentHandler,
        on_popup_bounds: PopupBoundsHandler,
    ) -> Self {
        Self {
            open: extensions.open,
            rows: extensions.in_window(private),
            pinned: pinned.to_vec(),
            anchor: extensions.anchor.clone(),
            room: usize::MAX,
            shown: extensions.shown.clone(),
            gap: navigation::GAP,
            popup: extensions.popup.as_ref().map(|(_, size)| *size),
            end: false,
            opacity: 1.,
            on_intent,
            on_popup_bounds,
        }
    }

    /// Has the panel line up with the button's end.
    pub fn end(mut self) -> Self {
        self.end = true;
        self
    }

    /// Puts `gap` between the buttons, as between the tools around them.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Gives buttons to as many pinned extensions as `room` at most.
    pub fn room(mut self, room: usize) -> Self {
        self.room = room;
        self
    }

    /// How many buttons there are: that of the extensions, and those of the
    /// pinned extensions there is room for.
    pub fn tools(&self) -> usize {
        1 + self.pinned_shown().len()
    }

    /// The pinned extensions with a button, in their order: those listed
    /// here that are on, as many as there is room for.
    fn pinned_shown(&self) -> Vec<&Extension> {
        self.pinned
            .iter()
            .filter_map(|id| self.rows.iter().find(|row| &row.id == id))
            .filter(|extension| extension.enabled)
            .take(self.room)
            .collect()
    }

    /// How opaque the button is: the sidebar that holds it folds.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

/// The popover's look while it shows a popup: edge to edge, as large as
/// its document asked, with the place where the engine puts the popup's
/// page.
fn popup(panel: Popover, size: Option<(f32, f32)>, on_bounds: PopupBoundsHandler) -> Popover {
    // Until its document says how large it is, the popover keeps the size
    // of the smallest popup, out of sight under the page.
    let (width, height) = size.unwrap_or((25., 25.));
    panel.width(px(width)).child(
        div().w(px(width)).h(px(height)).child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| on_bounds(bounds, window, cx),
            )
            .size_full(),
        ),
    )
}

/// An extension's icon: the one it shows on the page in view, else its
/// manifest's. Faint while the extension is off, or off on the page; on a
/// button, with its badge over its corner, as Chrome draws it (`cornered`).
fn icon_of(extension: &Extension, shown: Option<&Shown>, cornered: bool, cx: &App) -> AnyElement {
    let icon = match (shown.and_then(|shown| shown.icon.as_ref()), &extension.icon) {
        (Some((_, image)), _) => img(image.clone()).size(px(ICON)).into_any_element(),
        (None, Some(icon)) => img(icon.clone()).size(px(ICON)).into_any_element(),
        (None, None) => Icon::new(IconName::PuzzlePiece)
            .size(px(ICON))
            .into_any_element(),
    };
    let off = !extension.enabled || shown.is_some_and(|shown| !shown.enabled);
    div()
        .relative()
        .flex()
        .flex_none()
        .size(px(ICON))
        .child(div().flex().when(off, |icon| icon.opacity(OFF)).child(icon))
        .when_some(
            badged(extension, shown).filter(|_| cornered),
            |icon, shown| {
                icon.child(
                    div()
                        .absolute()
                        .right(px(-6.))
                        .bottom(px(-5.))
                        .child(badge(shown, cx)),
                )
            },
        )
        .into_any_element()
}

/// What an extension shows when it shows a badge.
fn badged<'a>(extension: &Extension, shown: Option<&'a Shown>) -> Option<&'a Shown> {
    shown.filter(|shown| extension.enabled && !shown.badge.is_empty())
}

/// The badge an extension sets: a few characters on its colour, or on the
/// accent when it sets none.
fn badge(shown: &Shown, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    let fill = shown.badge_color.unwrap_or(colors.accent);
    let ink = shown.badge_text_color.unwrap_or_else(|| readable_on(fill));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(px(BADGE))
        .min_w(px(BADGE))
        .max_w(px(3. * BADGE))
        .px(px(3.))
        .rounded(px(BADGE / 2.))
        .bg(fill)
        .text_color(ink)
        .text_size(px(BADGE_TEXT))
        .font_weight(FontWeight::BOLD)
        .line_height(relative(1.))
        .overflow_hidden()
        .child(shown.badge.clone())
}

/// Black or white, whichever reads on `fill`.
fn readable_on(fill: Rgba) -> Rgba {
    let light = 0.2126 * fill.r + 0.7152 * fill.g + 0.0722 * fill.b;
    if light > 0.6 {
        gpui::rgb(0x000000)
    } else {
        gpui::rgb(0xffffff)
    }
}

/// The button of a row that pins its extension, or unpins it: pressed
/// while it is pinned.
fn pin(at: usize, id: String, pinned: bool, on_intent: &IntentHandler) -> Button {
    let on_intent = on_intent.clone();
    // A button of its own for each: the tooltip, built as the pointer
    // comes, then names what a press does now.
    let key = if pinned {
        "extension-unpin"
    } else {
        "extension-pin"
    };
    Button::new((key, at))
        .icon(IconName::PushPin)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .shape(Shape::Rounded)
        .muted()
        .open(pinned)
        .tooltip(
            if pinned { "Unpin" } else { "Pin to toolbar" },
            None::<SharedString>,
        )
        .on_click(move |_, window, cx| {
            // The row under the button would take the press as its own.
            cx.stop_propagation();
            on_intent(Intent::PinExtension(id.clone(), !pinned), window, cx)
        })
}

/// The list of the extensions, a row for each, or what the popover says
/// with none.
fn list(
    rows: Vec<Extension>,
    shown: &HashMap<String, Shown>,
    pinned: &[String],
    on_intent: &IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if rows.is_empty() {
        return list_popover::empty(
            IconName::PuzzlePiece,
            "No extensions",
            "Add them from the Chrome Web Store.",
        )
        .into_any_element();
    }
    let mut list = list_popover::rows("extensions-list", OptionRow::HEIGHT);
    for (at, extension) in rows.into_iter().enumerate() {
        let on_intent = on_intent.clone();
        let id = extension.id.clone();
        let is_pinned = pinned.contains(&id);
        // One that is off has no button to pin, unless it was pinned: it
        // can be unpinned then.
        let pin =
            (extension.enabled || is_pinned).then(|| pin(at, id.clone(), is_pinned, &on_intent));
        // A row has no corner for the badge: it stands at the row's end,
        // before the pin.
        let ends = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .children(badged(&extension, shown.get(&id)).map(|shown| badge(shown, cx)))
            .children(pin);
        // The row is the press: the keys reach it with Tab, and Enter
        // presses it as the pointer does.
        let slot: ElementId = ("extension", at).into();
        let row = OptionRow::new(("extension-row", at), extension.name.clone())
            .leading(icon_of(&extension, shown.get(&extension.id), false, cx))
            .when_some(described(&extension), OptionRow::description)
            .meta(ends);
        let row =
            fndn::focus::pressable(div().id(slot.clone()), &slot, OptionRow::RADIUS, window, cx)
                .rounded(px(OptionRow::RADIUS))
                .on_click(move |_, window, cx| {
                    on_intent(Intent::OpenExtension(id.clone()), window, cx)
                })
                .child(row);
        list = list.row(("extension-slot", at), row);
    }
    list_popover::list(list).into_any_element()
}

/// A button of the extensions' own, `key` naming it: what the panel was
/// when it was pressed says whether releasing it opens the panel, since
/// pressing outside the open panel closes it, and the button is outside.
fn press_aware(
    key: ElementId,
    open_here: bool,
    button: Button,
    on_release: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> gpui::Div {
    let pressed_open = window.use_keyed_state(key, cx, |_, _| false);
    let note_press = {
        let pressed_open = pressed_open.clone();
        move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            pressed_open.update(cx, |was_open, _| *was_open = open_here);
        }
    };
    let button = button.open(open_here).on_click(move |_, window, cx| {
        if !*pressed_open.read(cx) {
            on_release(window, cx)
        }
    });
    div()
        .relative()
        .flex_none()
        .on_mouse_down(MouseButton::Left, note_press)
        .child(button)
}

impl RenderOnce for ExtensionsButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        let pinned: Vec<Extension> = self.pinned_shown().into_iter().cloned().collect();
        let shown = self.shown.clone();
        // The panel drops from the button it was opened from, or from that
        // of the extensions when that one has no button here.
        let anchor = self
            .anchor
            .clone()
            .filter(|id| pinned.iter().any(|extension| &extension.id == id));
        let dismiss = {
            let on_intent = self.on_intent.clone();
            move |window: &mut Window, cx: &mut App| {
                on_intent(Intent::DismissExtensions, window, cx)
            }
        };
        // One popover for the list and for the popup it opens: choosing an
        // extension changes what the popover holds, not the popover.
        let panel = match self.popup {
            Some(size) => popup(
                list_popover::bare(PANEL, open),
                size,
                self.on_popup_bounds.clone(),
            ),
            None => {
                let on_intent = self.on_intent.clone();
                let manage = list_popover::action("manage-extensions", "Manage extensions", false)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Run(Command::ShowExtensions), window, cx)
                    });
                list_popover::popover(
                    PANEL,
                    open,
                    "Extensions",
                    None,
                    list(
                        self.rows,
                        &self.shown,
                        &self.pinned,
                        &self.on_intent,
                        window,
                        cx,
                    ),
                    [manage.into_any_element()],
                )
            }
        };
        let panel = panel.on_dismiss(dismiss);
        let mut panel = Some(if self.end { panel.end() } else { panel });

        let mut tools = Vec::with_capacity(pinned.len() + 1);
        for extension in pinned {
            let here = anchor.as_deref() == Some(extension.id.as_str());
            let open_here = open && here;
            let on_intent = self.on_intent.clone();
            let id = extension.id.clone();
            let button = Button::new(ElementId::Name(
                format!("pinned-extension-{}", extension.id).into(),
            ))
            .picture(icon_of(&extension, shown.get(&extension.id), true, cx))
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .muted()
            .when(!open_here, |button| {
                // The title the extension gives its button, else its name.
                let title = shown
                    .get(&extension.id)
                    .map(|shown| shown.title.clone())
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| extension.name.clone().into());
                button.tooltip(title, None::<SharedString>)
            });
            let tool = press_aware(
                ElementId::Name(format!("pinned-extension-press-{}", extension.id).into()),
                open_here,
                button,
                move |window, cx| on_intent(Intent::OpenPinnedExtension(id.clone()), window, cx),
                window,
                cx,
            );
            tools.push(tool.when(here, |tool| tool.children(panel.take())));
        }
        let on_intent = self.on_intent.clone();
        let button = tool("extensions", IconName::PuzzlePiece)
            .when(!open || anchor.is_some(), |button| {
                button.tooltip("Extensions", None::<SharedString>)
            });
        let extensions = press_aware(
            "extensions-press".into(),
            open && anchor.is_none(),
            button,
            move |window, cx| on_intent(Intent::ToggleExtensions, window, cx),
            window,
            cx,
        );
        tools.push(extensions.children(panel.take()));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(self.gap))
            .opacity(self.opacity)
            .children(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(id: &str, in_private: bool) -> Extension {
        Extension {
            id: id.into(),
            name: id.into(),
            icon: None,
            popup: None,
            options: None,
            enabled: true,
            in_private,
            changes_privacy: false,
            overrides: Vec::new(),
            split_in_private: false,
        }
    }

    #[test]
    fn a_private_window_lists_the_extensions_allowed_there() {
        let mut extensions = Extensions::default();
        extensions.set_listed(vec![extension("a", false), extension("b", true)]);
        let ids = |private| -> Vec<String> {
            extensions
                .in_window(private)
                .into_iter()
                .map(|extension| extension.id)
                .collect()
        };
        assert_eq!(ids(false), ["a", "b"]);
        assert_eq!(ids(true), ["b"]);
    }

    #[test]
    fn the_panel_goes_with_its_popup() {
        let mut extensions = Extensions::default();
        let at = Bounds::new(gpui::point(px(0.), px(0.)), gpui::size(px(800.), px(600.)));
        extensions.open(at);
        assert!(!extensions.moved(at));
        assert!(extensions.moved(Bounds {
            origin: gpui::point(px(10.), px(0.)),
            ..at
        }));
        extensions.show_popup("a");
        extensions.popup_sized(300, 200);
        assert_eq!(extensions.popup, Some(("a".into(), Some((300., 200.)))));
        extensions.popup_closed();
        assert!(!extensions.is_open());
        // Closing the panel says there is a popup to close with it.
        extensions.show_popup("a");
        assert!(extensions.close());
        assert!(!extensions.close());
    }

    fn action(badge: &str, png: &[u8]) -> ExtensionAction {
        ExtensionAction {
            title: "Wappalyzer".into(),
            badge: badge.into(),
            badge_color: Some(0xff_33_66_99),
            badge_text_color: None,
            enabled: true,
            icon: Some(Arc::new(png.to_vec())),
        }
    }

    #[test]
    fn a_colour_of_the_engine_is_read_as_argb() {
        let color = color_of(0x80_33_66_99);
        assert_eq!(color, gpui::rgba(0x33_66_99_80));
        assert_eq!(readable_on(gpui::rgb(0xffffff)), gpui::rgb(0x000000));
        assert_eq!(readable_on(gpui::rgb(0x1a3c8c)), gpui::rgb(0xffffff));
    }

    #[test]
    fn the_buttons_are_read_again_for_another_page_or_after_a_change() {
        let mut extensions = Extensions::default();
        let mut off = extension("b", false);
        off.enabled = false;
        extensions.set_listed(vec![extension("a", false), off]);
        let page = Some(PageId(1));
        // Only those that are on are read.
        assert_eq!(extensions.actions_to_read(page, 2.), Some(vec!["a".into()]));
        assert_eq!(extensions.actions_to_read(page, 2.), None);
        assert!(extensions.actions_to_read(Some(PageId(2)), 2.).is_some());
        assert!(extensions.actions_to_read(Some(PageId(2)), 1.).is_some());
        extensions.actions_changed();
        assert!(extensions.actions_to_read(Some(PageId(2)), 1.).is_some());
        assert_eq!(extensions.actions_to_read(Some(PageId(2)), 1.), None);
    }

    #[test]
    fn an_icon_the_same_as_before_keeps_its_image() {
        let mut extensions = Extensions::default();
        extensions.take_actions(vec![("a".into(), action("3", b"one"))]);
        let image = |extensions: &Extensions| {
            extensions.shown["a"]
                .icon
                .as_ref()
                .map(|(_, image)| image.clone())
        };
        let before = image(&extensions).expect("an icon");
        extensions.take_actions(vec![("a".into(), action("4", b"one"))]);
        assert!(Arc::ptr_eq(&before, &image(&extensions).expect("an icon")));
        assert_eq!(extensions.shown["a"].badge.as_ref(), "4");
        extensions.take_actions(vec![("a".into(), action("4", b"two"))]);
        assert!(!Arc::ptr_eq(&before, &image(&extensions).expect("an icon")));
        // One the engine no longer tells of shows its manifest's icon.
        extensions.take_actions(Vec::new());
        assert!(extensions.shown.is_empty());
    }

    #[test]
    fn a_row_says_what_the_user_should_know() {
        let mut off = extension("a", false);
        off.enabled = false;
        off.changes_privacy = true;
        assert_eq!(described(&off), Some("Off"));
        let mut privacy = extension("b", false);
        privacy.changes_privacy = true;
        assert_eq!(described(&privacy), Some("Can change privacy"));
        privacy.overrides = vec!["webrtc.ip_handling_policy".into()];
        assert_eq!(described(&privacy), Some("Overrides privacy"));
        assert_eq!(described(&extension("c", false)), None);
    }
}
