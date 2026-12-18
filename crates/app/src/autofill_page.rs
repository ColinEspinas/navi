//! The page of the addresses and cards: those saved, to add, change and
//! delete; whether the browser offers to save them when a form with one is
//! sent, and the sites it never offers for.
//!
//! A card is shown by its network and last four digits. Its whole number
//! shows, and its edit opens, only once the system checked that the user
//! is who they say: see [`user_check`]. Its security code is never kept,
//! nor asked for. Deleting asks first.
//!
//! The page outlives the tab it is shown in: the shell starts it over when
//! it is opened anew.

use crate::{
    autofill::Autofill,
    built_in_page::{self, card},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
    user_check::{self, Checked},
};
use browser_core::{
    Settings,
    autofill::{
        Address, Card, EntryId, Kind,
        card::{CardNumber, Expiry},
    },
    sealed::Opening,
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card as Panel, CardBody,
    CardFooter, EmptyState, EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Shape, Switch,
    TextField, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, Styled as _,
    WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};

/// The width of the names of the fields of a form, before the fields.
const LABEL_WIDTH: f32 = 112.;
/// The height of a row of the lists: a table's row.
const ROW_HEIGHT: f32 = 44.;
const GLYPH: f32 = 16.;

/// What has to be checked with the system before it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guarded {
    Reveal(EntryId),
    Edit(EntryId),
}

impl Guarded {
    /// Why the system is asked, in the words it shows.
    fn reason(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Confirm it's you to show a card number.",
            Guarded::Edit(_) => "Confirm it's you to edit a card.",
        }
    }

    /// What the browser's own dialog asks when the system cannot.
    fn question(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Show the card number?",
            Guarded::Edit(_) => "Edit the card?",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Show",
            Guarded::Edit(_) => "Edit",
        }
    }
}

/// The fields of the form of an address, in its order, with their labels.
const ADDRESS_FIELDS: [(&str, &str); 10] = [
    ("Name", ""),
    ("Organization", ""),
    ("Street", ""),
    ("Line 2", "Apartment, suite, floor"),
    ("City", ""),
    ("State or region", ""),
    ("Postal code", ""),
    ("Country", ""),
    ("Phone", ""),
    ("Email", ""),
];

/// The fields of the form of a card.
const CARD_FIELDS: [(&str, &str); 3] = [
    ("Name on card", ""),
    ("Card number", ""),
    ("Expires", "MM/YY"),
];

/// An address or a card as its list shows it.
struct Listed {
    glyph: IconName,
    title: SharedString,
    description: SharedString,
}

/// An address or a card being added or changed: its fields, in the order
/// of [`ADDRESS_FIELDS`] or [`CARD_FIELDS`].
struct Editing {
    kind: Kind,
    /// `None` for one being added.
    id: Option<EntryId>,
    fields: Vec<Entity<TextField>>,
}

pub struct AutofillPage {
    autofill: Entity<Autofill>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    /// The card whose number the user had shown.
    revealed: Option<EntryId>,
    /// What the user asked to delete, while they are asked whether to.
    deleting: Option<(Kind, EntryId, SharedString)>,
    editing: Option<Editing>,
    /// The system cannot check the user: the browser asks in its own
    /// dialog, saying why.
    asking_instead: Option<(Guarded, String)>,
    /// What the last change came to, or what is wrong with the form.
    said: Option<SharedString>,
}

impl AutofillPage {
    pub fn new(autofill: Entity<Autofill>, cx: &mut Context<Self>) -> Self {
        cx.observe(&autofill, |_, _, cx| cx.notify()).detach();
        Self {
            autofill,
            settings: Settings::default(),
            on_intent: None,
            revealed: None,
            deleting: None,
            editing: None,
            asking_instead: None,
            said: None,
        }
    }

    /// What the page is drawn with this time: the settings and how to
    /// change them.
    pub fn follow(&mut self, settings: &Settings, on_intent: IntentHandler) {
        if self.settings != *settings {
            self.settings = settings.clone();
        }
        self.on_intent = Some(on_intent);
    }

    /// Starts over: the lists, every card number hidden. For a page opened
    /// anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.revealed = None;
        self.deleting = None;
        self.editing = None;
        self.asking_instead = None;
        self.said = None;
        cx.notify();
    }

    fn change_settings(&self, edit: impl Fn(&mut Settings), window: &mut Window, cx: &mut App) {
        let mut changed = self.settings.clone();
        edit(&mut changed);
        if let Some(on_intent) = &self.on_intent {
            on_intent(Intent::ChangeSettings(changed), window, cx);
        }
    }

    /// Has the system check the user, then does `guarded`.
    fn check_then(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        let answer = user_check::check(window, guarded.reason());
        cx.spawn_in(window, async move |view, cx| {
            let Ok(checked) = answer.await else { return };
            let _ = view.update_in(cx, |view, window, cx| match checked {
                Checked::Confirmed => view.carry_out(guarded, window, cx),
                Checked::Refused => {}
                Checked::CannotAsk(why) => {
                    log::info!(
                        "the system cannot check the user ({why}): the browser asks instead"
                    );
                    view.asking_instead = Some((guarded, why));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn carry_out(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        match guarded {
            Guarded::Reveal(id) => self.revealed = Some(id),
            Guarded::Edit(id) => {
                let card = self.autofill.read(cx).store().card(id).map(|saved| {
                    let card = &saved.card;
                    [
                        card.name.clone(),
                        card.number.grouped(),
                        card.expiry.map(Expiry::short).unwrap_or_default(),
                    ]
                });
                if let Some(values) = card {
                    self.edit(Kind::Card, Some(id), &values, window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Opens the form of a `kind`, with `values` in its fields.
    fn edit(
        &mut self,
        kind: Kind,
        id: Option<EntryId>,
        values: &[String],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels: &[(&str, &str)] = match kind {
            Kind::Address => &ADDRESS_FIELDS,
            Kind::Card => &CARD_FIELDS,
        };
        let fields = labels
            .iter()
            .enumerate()
            .map(|(at, (_, placeholder))| {
                let value = values.get(at).cloned().unwrap_or_default();
                let placeholder = *placeholder;
                cx.new(|cx| {
                    let mut field = TextField::new(window, cx).placeholder(placeholder);
                    field.set_text(value, cx);
                    field
                })
            })
            .collect();
        self.editing = Some(Editing { kind, id, fields });
        self.revealed = None;
        self.said = None;
        cx.notify();
    }

    fn edit_address(&mut self, id: EntryId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(saved) = self.autofill.read(cx).store().address(id) else {
            return;
        };
        let address = &saved.address;
        let lines = address.street_lines();
        let values = [
            address.name.clone(),
            address.organization.clone(),
            lines.first().copied().unwrap_or_default().to_string(),
            lines.get(1..).unwrap_or_default().join(", "),
            address.city.clone(),
            address.region.clone(),
            address.postal_code.clone(),
            address.country.clone(),
            address.phone.clone(),
            address.email.clone(),
        ];
        self.edit(Kind::Address, Some(id), &values, window, cx);
    }

    /// Saves the address or card of the form, or says what is wrong with it.
    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref() else {
            return;
        };
        let values: Vec<String> = editing
            .fields
            .iter()
            .map(|field| field.read(cx).text().trim().to_string())
            .collect();
        let (kind, id) = (editing.kind, editing.id);
        let done = match kind {
            Kind::Address => {
                let address = address_of(&values);
                if address.is_empty() {
                    self.said = Some("Fill in at least one field.".into());
                    cx.notify();
                    return;
                }
                self.autofill.update(cx, |autofill, cx| match id {
                    Some(id) => autofill.replace_address(id, address, cx),
                    None => autofill.save_address(address, None, cx).map(|_| true),
                })
            }
            Kind::Card => {
                let card = match card_of(&values) {
                    Ok(card) => card,
                    Err(problem) => {
                        self.said = Some(problem.into());
                        cx.notify();
                        return;
                    }
                };
                self.autofill.update(cx, |autofill, cx| match id {
                    Some(id) => autofill.replace_card(id, card, cx),
                    None => autofill.save_card(card, None, cx).map(|_| true),
                })
            }
        };
        // Saved, the list shows it: only a problem is told.
        self.said = match done {
            Ok(true) => {
                self.editing = None;
                None
            }
            Ok(false) => Some("Another saved card has this number.".into()),
            Err(error) => Some(format!("Couldn't save the changes: {error:#}").into()),
        };
        cx.notify();
    }

    /// Where the store stands, under the page's title, and whether that is
    /// a problem.
    fn standing(&self, cx: &App) -> (SharedString, bool) {
        match self.autofill.read(cx).opening() {
            Opening::Opened => (
                "Encrypted on this computer. Your system confirms it's you before a card \
                 number shows."
                    .into(),
                false,
            ),
            Opening::SetAside { kept_at, .. } => (
                format!(
                    "Couldn't read your saved addresses and cards, so a new list started. \
                     The old file is at {}.",
                    kept_at.display()
                )
                .into(),
                true,
            ),
            Opening::Unavailable(why) => (
                format!("Can't save addresses or cards right now: {why}").into(),
                true,
            ),
        }
    }

    /// A row of a list: its icon, what it is known by and a line more, and
    /// what can be done with it.
    fn row(
        id: impl Into<gpui::ElementId>,
        listed: Listed,
        actions: Vec<AnyElement>,
        last: bool,
        cx: &App,
    ) -> AnyElement {
        let Listed {
            glyph,
            title,
            description,
        } = listed;
        let colors = cx.theme().colors();
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .min_h(px(ROW_HEIGHT))
            .px(px(tokens::SPACE_3))
            .text_size(px(tokens::TEXT_SM))
            .when(!last, |row| row.border_b_1().border_color(colors.line_soft))
            .child(Icon::new(glyph).size(px(GLYPH)).color(colors.ink_3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(title),
                    )
                    .when(!description.is_empty(), |text| {
                        text.child(div().truncate().text_color(colors.ink_2).child(description))
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .children(actions),
            )
            .into_any_element()
    }

    fn empty(title: &'static str, hint: &'static str, glyph: IconName) -> AnyElement {
        CardBody::new()
            .child(
                EmptyState::new(title)
                    .hint(hint)
                    .icon(glyph)
                    .size(EmptyStateSize::Block),
            )
            .into_any_element()
    }

    fn addresses(&self, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let saved = self.autofill.read(cx).store().addresses();
        let panel = Panel::new().title("Addresses");
        if saved.is_empty() {
            return panel
                .child(Self::empty(
                    "No saved addresses",
                    "Offers to save the address when you send a form with one.",
                    IconName::MapPin,
                ))
                .into_any_element();
        }
        let last = saved.len() - 1;
        let rows = saved.iter().enumerate().map(|(place, saved)| {
            let id = saved.id;
            let title: SharedString = saved.address.title().into();
            let edit = {
                let view = view.clone();
                small(("edit-address", id.0), IconName::PencilSimple, "Edit").on_click(
                    move |_, window, cx| {
                        let _ = view.update(cx, |view, cx| view.edit_address(id, window, cx));
                    },
                )
            };
            let delete = {
                let (view, title) = (view.clone(), title.clone());
                small(("delete-address", id.0), IconName::Trash, "Delete").on_click(
                    move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.deleting = Some((Kind::Address, id, title.clone()));
                            cx.notify();
                        });
                    },
                )
            };
            Self::row(
                ("saved-address", id.0),
                Listed {
                    glyph: IconName::MapPin,
                    title,
                    description: saved.address.description().into(),
                },
                vec![edit.into_any_element(), delete.into_any_element()],
                place == last,
                cx,
            )
        });
        panel.children(rows).into_any_element()
    }

    fn cards(&self, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let saved = self.autofill.read(cx).store().cards();
        let panel = Panel::new().title("Cards");
        if saved.is_empty() {
            return panel
                .child(Self::empty(
                    "No saved cards",
                    "Offers to save the card when you pay with one. Never its security code.",
                    IconName::CreditCard,
                ))
                .into_any_element();
        }
        let last = saved.len() - 1;
        let act = |guarded: Guarded| {
            let view = view.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.check_then(guarded, window, cx));
            }
        };
        let rows = saved.iter().enumerate().map(|(place, saved)| {
            let id = saved.id;
            let shown = self.revealed == Some(id);
            let title: SharedString = if shown {
                format!(
                    "{} {}",
                    saved.card.number.network().name(),
                    saved.card.number.grouped()
                )
                .into()
            } else {
                saved.card.title().into()
            };
            let reveal = if shown {
                let view = view.clone();
                small(("hide-card", id.0), IconName::EyeSlash, "Hide number").on_click(
                    move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.revealed = None;
                            cx.notify();
                        });
                    },
                )
            } else {
                small(("show-card", id.0), IconName::Eye, "Show number")
                    .on_click(act(Guarded::Reveal(id)))
            };
            let edit = small(("edit-card", id.0), IconName::PencilSimple, "Edit")
                .on_click(act(Guarded::Edit(id)));
            let delete = {
                let (view, title) = (view.clone(), SharedString::from(saved.card.title()));
                small(("delete-card", id.0), IconName::Trash, "Delete").on_click(move |_, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.deleting = Some((Kind::Card, id, title.clone()));
                        cx.notify();
                    });
                })
            };
            Self::row(
                ("saved-card", id.0),
                Listed {
                    glyph: IconName::CreditCard,
                    title,
                    description: saved.card.description().into(),
                },
                vec![
                    reveal.into_any_element(),
                    edit.into_any_element(),
                    delete.into_any_element(),
                ],
                place == last,
                cx,
            )
        });
        panel.children(rows).into_any_element()
    }

    /// Whether the browser offers to save addresses and cards, and the
    /// sites it never offers for.
    fn saving(&self, cx: &mut Context<Self>) -> AnyElement {
        let switch = |id: &'static str, on: bool, set: fn(&mut Settings, bool)| {
            let view = cx.weak_entity();
            Switch::new(id, on).on_change(move |on, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.change_settings(|settings| set(settings, on), window, cx)
                });
            })
        };
        let mut rows = vec![
            SettingRow::new(
                "Offer to save addresses",
                "Asks when you send a form with an address. Private windows never ask.",
                switch(
                    "offer-saving-addresses",
                    self.settings.offer_saving_addresses,
                    |settings, on| settings.offer_saving_addresses = on,
                ),
            ),
            SettingRow::new(
                "Offer to save cards",
                "Asks when you pay with a card. Private windows never ask.",
                switch(
                    "offer-saving-cards",
                    self.settings.offer_saving_cards,
                    |settings, on| settings.offer_saving_cards = on,
                ),
            ),
        ];
        let store = self.autofill.read(cx).store();
        let never: Vec<(Kind, String)> = [Kind::Address, Kind::Card]
            .into_iter()
            .flat_map(|kind| {
                store
                    .never_saved(kind)
                    .map(move |site| (kind, site.to_string()))
            })
            .collect();
        rows.extend(never.into_iter().enumerate().map(|(place, (kind, site))| {
            let autofill = self.autofill.clone();
            let hint = match kind {
                Kind::Address => "Never saves addresses",
                Kind::Card => "Never saves cards",
            };
            SettingRow::new(
                site.clone(),
                hint,
                Button::new(("autofill-never-remove", place))
                    .label("Remove")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, _, cx| {
                        let removed = autofill.update(cx, |autofill, cx| {
                            autofill.set_never(kind, &site, false, cx)
                        });
                        if let Err(error) = removed {
                            log::error!("a site could not be taken off the list: {error:#}");
                        }
                    }),
            )
        }));
        card(Panel::new().title("Saving"), rows)
    }

    /// The form of the address or card being added or changed.
    fn form(&self, editing: &Editing, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let labels: &[(&str, &str)] = match editing.kind {
            Kind::Address => &ADDRESS_FIELDS,
            Kind::Card => &CARD_FIELDS,
        };
        let title = match (editing.kind, editing.id) {
            (Kind::Address, None) => "New address",
            (Kind::Address, Some(_)) => "Edit address",
            (Kind::Card, None) => "New card",
            (Kind::Card, Some(_)) => "Edit card",
        };
        let rows =
            labels
                .iter()
                .zip(&editing.fields)
                .enumerate()
                .map(|(at, ((label, _), field))| {
                    CardBody::new().divided(at > 0).child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SPACE_3))
                            .child(
                                div()
                                    .w(px(LABEL_WIDTH))
                                    .flex_none()
                                    .text_size(px(tokens::TEXT_SM))
                                    .text_color(colors.ink_2)
                                    .child(*label),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(InputGroup::new(("autofill-field", at), field.clone())),
                            ),
                    )
                });
        let save = {
            let view = view.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.save_edit(cx));
            }
        };
        let cancel = {
            let view = view.clone();
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    view.editing = None;
                    view.said = None;
                    cx.notify();
                });
            }
        };
        Panel::new()
            .title(title)
            .children(rows)
            .child(
                CardFooter::new()
                    .child(div().flex_1())
                    .child(
                        Button::new("autofill-edit-cancel")
                            .label("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(cancel),
                    )
                    .child(
                        Button::new("autofill-edit-save")
                            .label("Save")
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(save),
                    ),
            )
            .into_any_element()
    }

    /// The dialogs of the page: deleting, and asking in place of the
    /// system.
    fn dialogs(&self, view: &WeakEntity<Self>) -> [AlertDialog; 2] {
        let update = |change: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    change(view, window, cx);
                    cx.notify();
                });
            }
        };
        let deleting = AlertDialog::new("confirm-delete-autofill", self.deleting.is_some())
            .title(match &self.deleting {
                Some((Kind::Card, _, _)) => "Delete card?",
                _ => "Delete address?",
            })
            .description(match &self.deleting {
                Some((_, _, title)) => format!("This deletes {title}. You can't undo this."),
                None => String::new(),
            })
            .action("Delete")
            .danger()
            .on_cancel(update(|view, _, _| view.deleting = None))
            .on_action(update(|view, _, cx| {
                let Some((kind, id, _)) = view.deleting.take() else {
                    return;
                };
                let removed = view
                    .autofill
                    .update(cx, |autofill, cx| autofill.remove(kind, id, cx));
                view.said = Some(match (removed, kind) {
                    (Ok(_), Kind::Address) => "Address deleted".into(),
                    (Ok(_), Kind::Card) => "Card deleted".into(),
                    (Err(error), _) => format!("Couldn't delete it: {error:#}").into(),
                });
                if view.revealed == Some(id) {
                    view.revealed = None;
                }
            }));
        let instead = self.asking_instead.as_ref();
        let asking_instead = AlertDialog::new("autofill-confirm-without-system", instead.is_some())
            .title(instead.map_or("", |(guarded, _)| guarded.question()))
            .description(
                "Your system can't confirm it's you here. Anyone at this computer can \
                 answer, so lock it when you leave.",
            )
            .action(instead.map_or("", |(guarded, _)| guarded.action()))
            .on_cancel(update(|view, _, _| view.asking_instead = None))
            .on_action(update(|view, window, cx| {
                if let Some((guarded, _)) = view.asking_instead.take() {
                    view.carry_out(guarded, window, cx);
                }
            }));
        [deleting, asking_instead]
    }
}

/// A small button of a row: an icon, and what it does as its tooltip.
fn small(id: impl Into<gpui::ElementId>, icon: IconName, tip: &'static str) -> Button {
    Button::new(id)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .shape(Shape::Rounded)
        .muted()
        .tooltip(tip, None::<SharedString>)
}

/// The address the fields of its form hold, in the order of
/// [`ADDRESS_FIELDS`].
fn address_of(values: &[String]) -> Address {
    let value = |at: usize| values.get(at).cloned().unwrap_or_default();
    let street = [value(2), value(3)]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    Address {
        name: value(0),
        organization: value(1),
        street,
        city: value(4),
        region: value(5),
        postal_code: value(6),
        country: value(7),
        phone: value(8),
        email: value(9),
    }
    .tidied()
}

/// The card the fields of its form hold, in the order of [`CARD_FIELDS`],
/// or what is wrong with them.
fn card_of(values: &[String]) -> Result<Card, &'static str> {
    let value = |at: usize| values.get(at).map(String::as_str).unwrap_or_default();
    let number = CardNumber::parse(value(1)).ok_or("Enter a valid card number.")?;
    let expiry = match value(2) {
        "" => None,
        text => Some(Expiry::read(text).ok_or("Enter the expiry as MM/YY.")?),
    };
    Ok(Card {
        name: value(0).to_string(),
        number,
        expiry,
    })
}

impl Render for AutofillPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let colors = cx.theme().colors();
        let (standing, failed) = self.standing(cx);
        let add = |kind: Kind| {
            cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.edit(kind, None, &[], window, cx);
            })
        };
        let header = PageHeader::new("Addresses and cards")
            .description(if failed { "" } else { standing.as_ref() }.to_string())
            .action(
                Button::new("add-address")
                    .icon(IconName::Plus)
                    .label("Add address")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(add(Kind::Address)),
            )
            .action(
                Button::new("add-card")
                    .icon(IconName::Plus)
                    .label("Add card")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(add(Kind::Card)),
            );
        let line = |text: SharedString, color| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(color)
                .child(text)
                .into_any_element()
        };
        let mut children = vec![header.into_any_element()];
        if failed {
            children.push(line(standing, colors.red));
        }
        if let Some(said) = self.said.clone() {
            children.push(line(said, colors.ink_2));
        }
        match &self.editing {
            Some(editing) => children.push(self.form(editing, &view, cx)),
            None => {
                children.push(self.addresses(&view, cx));
                children.push(self.cards(&view, cx));
                children.push(self.saving(cx));
            }
        }
        children.extend(self.dialogs(&view).map(IntoElement::into_any_element));
        built_in_page::column(window, cx, "autofill-page", children)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_form_of_an_address_gives_its_street_on_two_lines() {
        let address = address_of(&strings(&[
            "Ada Lovelace",
            "",
            "12 St James's Square",
            "Flat 3",
            "London",
            "",
            "SW1Y 4JH",
            "United Kingdom",
            "",
            "",
        ]));
        assert_eq!(address.street, "12 St James's Square\nFlat 3");
        assert_eq!(address.city, "London");
        assert!(address_of(&strings(&[""; 10])).is_empty());
    }

    #[test]
    fn the_form_of_a_card_says_what_is_wrong() {
        let card = card_of(&strings(&["Ada", "4242 4242 4242 4242", "04/28"]));
        assert_eq!(
            card.map(|card| card.number.last_four().to_string()),
            Ok("4242".into())
        );
        assert_eq!(
            card_of(&strings(&["Ada", "4242 4242 4242 4241", ""])).map(|_| ()),
            Err("Enter a valid card number.")
        );
        assert_eq!(
            card_of(&strings(&["Ada", "4242 4242 4242 4242", "soon"])).map(|_| ()),
            Err("Enter the expiry as MM/YY.")
        );
        assert!(card_of(&strings(&["", "4242424242424242", ""])).is_ok());
    }
}
