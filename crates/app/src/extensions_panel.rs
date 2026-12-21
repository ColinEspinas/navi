//! The extensions: a button among the window's tools, beside the buttons
//! that go back and forward, and the panel that drops from it with the
//! extensions the user added.
//!
//! The panel is fndn's popover over a glide list of option rows, as a menu
//! is: each extension's icon and name, and a few words when it is off or
//! may change the privacy settings. Choosing one shows what it shows when
//! its button is pressed, its popup, in the same popover; one with no
//! popup opens its settings in a tab. Under the list, Chrome's page of the
//! extensions, where they are added, turned off and removed.
//!
//! In a private window only the extensions allowed in private windows are
//! listed: the others do not run there.

use crate::{
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, tool},
};
use browser_core::Command;
use engine::Extension;
use fndn::{
    Button, ButtonSize, ButtonVariant, EmptyState, GlideList, Icon, IconName, OptionRow, Popover,
    tokens,
};
use gpui::{
    App, Bounds, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, RenderOnce, SharedString, Styled as _, Window, canvas, div, img,
    point, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// The width of the list, and the popover's padding round it.
const LIST: f32 = 260.;
/// How tall the list grows before it scrolls.
const LIST_HEIGHT: f32 = 320.;
/// What separates the panel from the button, as every popover.
const PANEL_GAP: f32 = 6.;
/// An extension's icon, in the row's leading cell.
const ICON: f32 = 16.;
/// The corners of a popup: the popover's own.
pub const POPUP_RADIUS: f32 = tokens::RADIUS_CARD;

/// Tells where an extension's popup goes in the window.
pub type PopupBoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// What the shell keeps of the extensions of its window.
#[derive(Default)]
pub struct Extensions {
    /// The extensions the user added, as the engine last told them.
    listed: Vec<Extension>,
    /// The panel is open.
    open: bool,
    /// The extension whose popup the panel shows, and the size its
    /// document asked for, once it did.
    popup: Option<(String, Option<(f32, f32)>)>,
    /// Where the window was when the panel opened.
    window_at: Option<Bounds<Pixels>>,
}

impl Extensions {
    pub fn set_listed(&mut self, listed: Vec<Extension>) {
        self.listed = listed;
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
        private: bool,
        on_intent: IntentHandler,
        on_popup_bounds: PopupBoundsHandler,
    ) -> Self {
        Self {
            open: extensions.open,
            rows: extensions.in_window(private),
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

    /// How opaque the button is: the sidebar that holds it folds.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

/// The popover of a popup: edge to edge, as large as its document asked,
/// with the place where the engine puts the popup's page.
fn popup(size: Option<(f32, f32)>, on_bounds: PopupBoundsHandler) -> Popover {
    // Until its document says how large it is, the popover keeps the size
    // of the smallest popup, out of sight under the page.
    let (width, height) = size.unwrap_or((25., 25.));
    Popover::new("extension-popup", true)
        .flush()
        .width(px(width))
        .child(
            div().w(px(width)).h(px(height)).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .size_full(),
            ),
        )
}

/// The list of the extensions, and under it the way to Chrome's page of
/// them.
fn list(rows: Vec<Extension>, on_intent: IntentHandler) -> impl IntoElement {
    let empty = rows.is_empty().then(|| {
        div()
            .mx(px(-tokens::SPACE_2))
            .child(EmptyState::new("No extensions").hint("Add them from the Chrome Web Store."))
    });
    let list = (!rows.is_empty()).then(|| {
        let mut list = GlideList::new("extensions-list", px(OptionRow::HEIGHT))
            .radius(px(OptionRow::RADIUS))
            .max_height(px(LIST_HEIGHT));
        for (at, extension) in rows.into_iter().enumerate() {
            let on_intent = on_intent.clone();
            let id = extension.id.clone();
            let leading = match &extension.icon {
                Some(icon) => img(icon.clone()).size(px(ICON)).into_any_element(),
                None => Icon::new(IconName::PuzzlePiece)
                    .size(px(ICON))
                    .into_any_element(),
            };
            let row = OptionRow::new(("extension", at), extension.name.clone())
                .leading(leading)
                .when_some(described(&extension), OptionRow::description)
                .tab_stop(true)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::OpenExtension(id.clone()), window, cx)
                });
            list = list.row(("extension-slot", at), row);
        }
        // The list stands as far into the popover as its title.
        div().mx(px(-tokens::SPACE_2)).child(list)
    });
    let manage = Button::new("manage-extensions")
        .label("Manage extensions")
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Sm)
        .on_click(move |_, window, cx| on_intent(Intent::Run(Command::ShowExtensions), window, cx));
    div()
        .flex()
        .flex_col()
        .gap(px(tokens::SPACE_3))
        .pt(px(tokens::SPACE_1))
        .children(empty)
        .children(list)
        .child(div().flex().child(manage))
}

impl RenderOnce for ExtensionsButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let open = self.open;
        // Pressing outside the open panel closes it, and the button is
        // outside it: what the panel was when the button was pressed says
        // whether releasing it opens the panel.
        let pressed_open = window.use_keyed_state("extensions-press", cx, |_, _| false);
        let note_press = {
            let pressed_open = pressed_open.clone();
            move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                pressed_open.update(cx, |was_open, _| *was_open = open);
            }
        };
        let toggle = {
            let on_intent = self.on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                if !*pressed_open.read(cx) {
                    on_intent(Intent::ToggleExtensions, window, cx)
                }
            }
        };
        let button = tool("extensions", IconName::PuzzlePiece)
            .open(open)
            .on_click(toggle)
            .when(!open, |button| {
                button.tooltip("Extensions", None::<SharedString>)
            });
        let dismiss = {
            let on_intent = self.on_intent.clone();
            move |window: &mut Window, cx: &mut App| {
                on_intent(Intent::DismissExtensions, window, cx)
            }
        };
        let panel = match self.popup {
            Some(size) => popup(size, self.on_popup_bounds.clone()),
            // The list has the keys while it is open: Tab goes through the
            // extensions and the button under them, Escape closes it.
            None => Popover::new("extensions-panel", open)
                .takes_keys(true)
                .title("Extensions")
                .width(px(LIST + 2. * tokens::SPACE_3))
                .child(list(self.rows, self.on_intent.clone())),
        };
        let panel = panel
            .offset(point(px(0.), px(TOOL + PANEL_GAP)))
            .on_dismiss(dismiss);
        div()
            .relative()
            .flex_none()
            .opacity(self.opacity)
            .on_mouse_down(MouseButton::Left, note_press)
            .child(button)
            .child(if self.end { panel.end() } else { panel })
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
