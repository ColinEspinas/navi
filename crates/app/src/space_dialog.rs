//! The dialog that names a space and gives it its mark: for a new space,
//! before it is made, and for the space shown, to rename it.
//!
//! It follows fndn's dialog: a field for the name, then the icons and the
//! colours as toggle groups, each colour showing the icon chosen in it. The
//! name field has the keys as it opens; Enter saves and Escape backs out. A
//! new space left without a name takes the one the field suggests.

use crate::space_bar::{color_of, icon_label, icon_of};
use browser_core::{SpaceColor, SpaceIcon, SpaceId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, Field, InputGroup, Shape,
    TextField, Toggle, ToggleGroup, tokens,
};
use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, px,
};

/// What the dialog is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editing {
    /// A space to make.
    New,
    /// This space, to rename and mark anew.
    Space(SpaceId),
}

/// What the user chose, once they saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub editing: Editing,
    /// The name typed, as typed: the session has a blank name stand for
    /// one of its own.
    pub name: String,
    pub icon: SpaceIcon,
    pub color: Option<SpaceColor>,
}

pub enum SpaceDialogEvent {
    /// The user saved, or backed out with nothing.
    Closed(Option<Chosen>),
}

pub struct SpaceDialog {
    editing: Option<Editing>,
    /// What the dialog was last open for: it keeps its words while it
    /// fades.
    last: Editing,
    name: Entity<TextField>,
    icon: SpaceIcon,
    color: Option<SpaceColor>,
}

impl EventEmitter<SpaceDialogEvent> for SpaceDialog {}

impl SpaceDialog {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            editing: None,
            last: Editing::New,
            name: cx.new(|cx| TextField::new(window, cx)),
            icon: SpaceIcon::default(),
            color: None,
        }
    }

    /// Opens the dialog for `editing`, with the name, the icon and the
    /// colour it starts on. A new space starts on an empty name, which
    /// `suggested` stands in for.
    pub fn open(
        &mut self,
        editing: Editing,
        name: &str,
        suggested: &str,
        icon: SpaceIcon,
        color: Option<SpaceColor>,
        cx: &mut Context<Self>,
    ) {
        self.editing = Some(editing);
        self.last = editing;
        self.icon = icon;
        self.color = color;
        let name = name.to_string();
        let suggested = suggested.to_string();
        self.name.update(cx, |field, cx| {
            field.set_placeholder(suggested, cx);
            field.set_text(name, cx);
            field.select_all(cx);
        });
        cx.notify();
    }

    /// Closes the dialog, saying what the user chose if they saved.
    fn close(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        let chosen = save.then(|| Chosen {
            editing,
            name: self.name.read(cx).text().to_string(),
            icon: self.icon,
            color: self.color,
        });
        cx.emit(SpaceDialogEvent::Closed(chosen));
        cx.notify();
    }

    /// Gives the keys to the name, unless they are in it already.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let focus = self.name_focus(cx);
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
    }

    fn name_focus(&self, cx: &App) -> FocusHandle {
        self.name.read(cx).focus_handle(cx)
    }
}

impl Render for SpaceDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (title, action) = match self.last {
            Editing::New => ("New space", "Create space"),
            Editing::Space(_) => ("Rename space", "Save"),
        };
        let theme = cx.theme();
        let icon = icon_of(self.icon);
        let icons = ToggleGroup::new(
            "space-icons",
            SpaceIcon::ALL
                .into_iter()
                .map(|icon| Toggle::new(icon_of(icon), icon_label(icon)))
                .collect(),
        )
        .muted()
        .chosen(SpaceIcon::ALL.iter().position(|each| *each == self.icon))
        .on_choose({
            let this = cx.entity();
            move |at, _, cx| {
                this.update(cx, |dialog, cx| {
                    if let Some(icon) = SpaceIcon::ALL.get(at) {
                        dialog.icon = *icon;
                        cx.notify();
                    }
                })
            }
        });
        // No colour first, then the colours of the palette, each on the
        // icon chosen.
        let colors = std::iter::once(Toggle::new(icon, "No colour"))
            .chain(
                SpaceColor::ALL
                    .into_iter()
                    .map(|color| Toggle::new(icon, color.label()).color(color_of(color, theme))),
            )
            .collect();
        let chosen_color = match self.color {
            None => Some(0),
            Some(color) => SpaceColor::ALL
                .iter()
                .position(|each| *each == color)
                .map(|at| at + 1),
        };
        let colors = ToggleGroup::new("space-colors", colors)
            .muted()
            .chosen(chosen_color)
            .on_choose({
                let this = cx.entity();
                move |at, _, cx| {
                    this.update(cx, |dialog, cx| {
                        dialog.color = at
                            .checked_sub(1)
                            .and_then(|at| SpaceColor::ALL.get(at).copied());
                        cx.notify();
                    })
                }
            });

        let save = cx.listener(|dialog, _: &ClickEvent, _, cx| dialog.close(true, cx));
        let cancel = cx.listener(|dialog, _: &ClickEvent, _, cx| dialog.close(false, cx));
        let entity = cx.entity();
        let dismissed = entity.clone();
        Dialog::new("space-dialog", self.editing.is_some())
            .title(title)
            .first_focus(&self.name_focus(cx))
            .on_dismiss(move |_, cx| dismissed.update(cx, |dialog, cx| dialog.close(false, cx)))
            .on_submit(move |_, cx| entity.update(cx, |dialog, cx| dialog.close(true, cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_4))
                    .child(
                        Field::new(
                            "space-name-label",
                            "Name",
                            InputGroup::new("space-name", self.name.clone()),
                        )
                        .focus(&self.name_focus(cx)),
                    )
                    .child(Field::new("space-icon-label", "Icon", icons))
                    .child(Field::new("space-color-label", "Colour", colors)),
            )
            .action(
                Button::new("space-dialog-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(cancel),
            )
            .action(
                Button::new("space-dialog-save")
                    .label(SharedString::from(action))
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(save),
            )
    }
}
