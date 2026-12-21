//! What a window does with the forms of its pages that ask for an address
//! or a card: it lists the saved ones under the field the user went into,
//! fills the form with the one chosen, and offers to save the address or
//! the card of a form the user sent.
//!
//! The engine describes the fields of the form, never what is in them, and
//! says which frame it is in and its origin, which it read itself.
//! [`browser_core::autofill`] reads what each field asks for. Nothing is
//! filled that the user did not choose, and only the fields of the part of
//! the form they are in: the shipping address, or the billing one. A card's
//! security code is never filled. A private tab never offers to save, and
//! may fill.

use super::{Shell, pages};
use crate::{
    autofill_list::{AutofillList, Suggestion},
    autofill_prompt::{self, Answer},
    login_list,
};
use browser_core::{
    Command, TabId,
    address::site_of,
    autofill::{
        Address, Card, EntryId, Kind, Offer,
        classify::Field,
        fill::{Fill, Form, sent},
    },
};
use engine::{FormField, FormFill, KeyPress, LoginFrame, PageEvent, Rect};
use fndn::layer::layer;
use fndn::motion::{self, Timing};
use gpui::{AnyElement, App, Context, IntoElement as _, ParentElement as _, Window, anchored, px};
use std::{rc::Rc, time::Duration};

/// How long the list waits, once the page said its field was left, before
/// it goes: a press in the list leaves the field too, and comes first.
const LEAVE_DELAY: Duration = Duration::from_millis(250);

/// What the window knows of the forms of its pages.
#[derive(Default)]
pub(super) struct Forms {
    /// What the user sent, offered to save, in the order they sent it: an
    /// address and a card of one form are two offers, one after the other.
    offers: Vec<SaveOffer>,
    /// Numbers the offers.
    offers_made: u64,
    /// The field the user was last in, in a page of the window, when it is
    /// one that is filled.
    field: Option<FormInView>,
    /// The list is open under that field.
    list_open: bool,
    /// The row of the list the highlight is on.
    highlighted: Option<usize>,
    /// The pointer went down in the list since it opened.
    list_pressed: bool,
    /// Counts the times the page said its field was left: a wait to close
    /// the list is over when another began.
    leaves: u64,
    /// The prompt last shown and the tab it was over, kept while it leaves.
    prompt_last: Option<(TabId, autofill_prompt::Offered)>,
    /// The prompt is in its place: the page leaves the pointer to it.
    prompt_settled: bool,
    /// The keys the open list takes from the page, as last asked.
    keys_held: Vec<KeyPress>,
}

/// What a form held, offered to save.
enum Saving {
    Address(Address),
    Card(Card),
}

struct SaveOffer {
    number: u64,
    tab: TabId,
    site: String,
    saving: Saving,
    /// The address or card saved already that the offer is to update.
    update: Option<EntryId>,
}

impl SaveOffer {
    fn kind(&self) -> Kind {
        match self.saving {
            Saving::Address(_) => Kind::Address,
            Saving::Card(_) => Kind::Card,
        }
    }
}

#[derive(Clone)]
struct FormInView {
    tab: TabId,
    at: LoginFrame,
    form: Rc<Form>,
    kind: Kind,
    /// The part of the form the field is in: what is filled.
    section: usize,
    /// Where the field is in its page, in the units of the page's place.
    bounds: Rect,
    /// The addresses or cards listed, by id, as they were when the user
    /// went in.
    entries: Vec<EntryId>,
}

/// A field as the engine describes it, as the classifier reads it.
fn field_of(field: &FormField) -> Field {
    Field {
        kind: field.kind.clone(),
        autocomplete: field.autocomplete.clone(),
        name: field.name.clone(),
        id: field.id.clone(),
        label: field.label.clone(),
        placeholder: field.placeholder.clone(),
        max_length: field.max_length,
    }
}

impl Shell {
    /// Takes in what a page says of its forms. `true` when the event was
    /// one of those.
    pub(super) fn form_event(
        &mut self,
        tab: TabId,
        private: bool,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            PageEvent::FormFieldEntered {
                at,
                fields,
                focused,
                bounds,
            } => self.form_field_entered(tab, at, fields, *focused, *bounds, cx),
            PageEvent::FormFieldLeft => self.form_field_left(tab, window, cx),
            PageEvent::FormSent { at, fields } => self.form_sent(tab, private, at, fields, cx),
            // The page went to another document: its fields went with it.
            PageEvent::Url(_) => {
                if self
                    .forms
                    .field
                    .as_ref()
                    .is_some_and(|field| field.tab == tab)
                {
                    self.close_autofill_list(cx);
                    self.forms.field = None;
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn form_field_entered(
        &mut self,
        tab: TabId,
        at: &LoginFrame,
        fields: &[FormField],
        focused: usize,
        bounds: Rect,
        cx: &mut Context<Self>,
    ) {
        let form = Form::new(fields.iter().map(field_of).collect());
        let Some((kind, section)) = form.kind_at(focused) else {
            self.close_autofill_list(cx);
            self.forms.field = None;
            return;
        };
        let entries = self.autofill_entries(kind, cx);
        log::debug!(
            "the user went into a field of a form for {kind:?}: {} to offer",
            entries.len()
        );
        self.forms.list_open = !entries.is_empty();
        self.forms.field = Some(FormInView {
            tab,
            at: at.clone(),
            form: Rc::new(form),
            kind,
            section,
            bounds,
            entries,
        });
        self.forms.highlighted = None;
        self.forms.list_pressed = false;
        self.forms.leaves += 1;
        cx.notify();
    }

    /// The ids of the saved addresses or cards, in the order they are
    /// listed.
    fn autofill_entries(&self, kind: Kind, cx: &App) -> Vec<EntryId> {
        let autofill = self.browser.read(cx).autofill().read(cx);
        let store = autofill.store();
        match kind {
            Kind::Address => store.addresses().iter().map(|saved| saved.id).collect(),
            Kind::Card => store.cards().iter().map(|saved| saved.id).collect(),
        }
    }

    fn form_field_left(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.forms.list_open
            || self
                .forms
                .field
                .as_ref()
                .is_none_or(|field| field.tab != tab)
        {
            return;
        }
        self.forms.leaves += 1;
        let leave = self.forms.leaves;
        cx.spawn_in(window, async move |shell, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            let _ = shell.update(cx, |shell, cx| {
                if shell.forms.leaves == leave && !shell.forms.list_pressed {
                    shell.close_autofill_list(cx);
                }
            });
        })
        .detach();
    }

    fn close_autofill_list(&mut self, cx: &mut Context<Self>) {
        if self.forms.list_open {
            self.forms.list_open = false;
            self.forms.highlighted = None;
            self.pages.set_overlay(pages::Over::AutofillList, None, 1.);
            cx.notify();
        }
    }

    fn form_sent(
        &mut self,
        tab: TabId,
        private: bool,
        at: &LoginFrame,
        fields: &[(FormField, String)],
        cx: &mut Context<Self>,
    ) {
        // Nothing of a private tab is kept.
        if private {
            return;
        }
        let settings = self.browser.read(cx).settings();
        let (addresses, cards) = (settings.offer_saving_addresses, settings.offer_saving_cards);
        if !addresses && !cards {
            return;
        }
        let sent = sent(
            fields
                .iter()
                .map(|(field, value)| (field_of(field), value.clone()))
                .collect(),
        );
        let site = site_of(&at.origin).to_string();
        let autofill = self.browser.read(cx).autofill().read(cx);
        let store = autofill.store();
        let mut offers = Vec::new();
        if let Some(card) = sent.card.filter(|_| cards) {
            match store.offer_card(&card, &site) {
                Offer::Nothing => {}
                offer => offers.push((Saving::Card(card), offer)),
            }
        }
        if let Some(address) = sent.address.filter(|_| addresses) {
            match store.offer_address(&address, &site) {
                Offer::Nothing => {}
                offer => offers.push((Saving::Address(address), offer)),
            }
        }
        log::debug!(
            "a form was sent with {} fields: {} to offer to save",
            fields.len(),
            offers.len()
        );
        if offers.is_empty() {
            return;
        }
        // A form sent again takes the place of what the last one offered.
        self.forms.offers.retain(|offer| offer.tab != tab);
        for (saving, offer) in offers {
            self.forms.offers_made += 1;
            self.forms.offers.push(SaveOffer {
                number: self.forms.offers_made,
                tab,
                site: site.clone(),
                saving,
                update: match offer {
                    Offer::Update(id) => Some(id),
                    _ => None,
                },
            });
        }
        cx.notify();
    }

    /// The offer to save over the page of `tab`, as the prompt shows it.
    fn autofill_offer_over(&self, tab: TabId) -> Option<autofill_prompt::Offered> {
        let offer = self.forms.offers.iter().find(|offer| offer.tab == tab)?;
        let (title, description) = match &offer.saving {
            Saving::Address(address) => (address.title(), address.description()),
            Saving::Card(card) => (card.title(), card.description()),
        };
        Some(autofill_prompt::Offered {
            number: offer.number,
            kind: offer.kind(),
            title: title.into(),
            description: description.into(),
            update: offer.update.is_some(),
        })
    }

    /// The user answered the offer numbered `number`.
    pub(super) fn answer_autofill_offer(
        &mut self,
        number: u64,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .forms
            .offers
            .iter()
            .position(|offer| offer.number == number)
        else {
            return;
        };
        let offer = self.forms.offers.remove(at);
        self.pages
            .set_overlay(pages::Over::AutofillPrompt, None, 1.);
        let kind = offer.kind();
        let autofill = self.browser.read(cx).autofill().clone();
        let done = autofill.update(cx, |autofill, cx| match (answer, offer.saving) {
            (Answer::NotNow, _) => Ok(()),
            (Answer::Never, _) => autofill.set_never(kind, &offer.site, true, cx),
            (Answer::Save, Saving::Address(address)) => autofill
                .save_address(address, offer.update, cx)
                .map(|id| log::info!("an address was saved: {id:?}")),
            (Answer::Save, Saving::Card(card)) => autofill
                .save_card(card, offer.update, cx)
                .map(|id| log::info!("a card was saved: {id:?}")),
        });
        if let Err(error) = done {
            log::error!("an address or a card could not be saved: {error:#}");
            let said = match kind {
                Kind::Address => "Couldn't save the address",
                Kind::Card => "Couldn't save the card",
            };
            self.tell(offer.tab, said, cx);
        }
        cx.notify();
    }

    /// Forgets what is offered over pages that are gone.
    pub(super) fn forget_forms_of_closed_tabs(&mut self) {
        let session = &self.session;
        self.forms
            .offers
            .retain(|offer| session.tab(offer.tab).is_some_and(|tab| tab.has_page()));
        if self
            .forms
            .field
            .as_ref()
            .is_some_and(|field| session.tab(field.tab).is_none_or(|tab| !tab.has_page()))
        {
            self.forms.field = None;
            self.forms.list_open = false;
        }
    }

    /// The tab whose page is in view, when it is a site's.
    fn form_site_in_view(&self) -> Option<TabId> {
        let tab = self.peek_in_view().or(self.session.active_id())?;
        let tab = self.session.tab(tab)?;
        (tab.built_in().is_none()).then(|| tab.id())
    }

    /// Fills the form the user was in with the address or card at `row` of
    /// the list, or opens the page where they are kept for its last row.
    fn fill_form_with(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.forms.field.clone() else {
            return;
        };
        self.close_autofill_list(cx);
        let Some(id) = field.entries.get(row).copied() else {
            if row == field.entries.len() {
                self.run(Command::ShowAutofill, window, cx);
            }
            return;
        };
        let autofill = self.browser.read(cx).autofill().read(cx);
        let store = autofill.store();
        let fills: Vec<Fill> = match field.kind {
            Kind::Address => store
                .address(id)
                .map(|saved| field.form.address_fills(field.section, &saved.address)),
            Kind::Card => store
                .card(id)
                .map(|saved| field.form.card_fills(field.section, &saved.card)),
        }
        .unwrap_or_default();
        if fills.is_empty() {
            return;
        }
        let fills = fills
            .into_iter()
            .map(|fill| FormFill {
                index: fill.index,
                values: fill.values,
            })
            .collect();
        self.engine
            .fill_form(pages::page_of(field.tab), &field.at, fills);
    }

    /// Takes a key the list holds, pressed in the page: `true` when it was
    /// the list's. Down and Up move the highlight, round from one end to
    /// the other; Enter fills with the row highlighted; Escape closes the
    /// list. The field keeps the keyboard, as with the login list.
    pub(super) fn autofill_list_key(
        &mut self,
        press: &KeyPress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keys_of_autofill_list().contains(press) {
            return false;
        }
        // Every address or card, and the row that opens their page.
        let rows = self
            .forms
            .field
            .as_ref()
            .map_or(1, |field| field.entries.len() + 1);
        match press.key.as_str() {
            "down" => {
                self.forms.highlighted =
                    Some(self.forms.highlighted.map_or(0, |row| (row + 1) % rows));
            }
            "up" => {
                self.forms.highlighted = Some(
                    self.forms
                        .highlighted
                        .map_or(rows - 1, |row| (row + rows - 1) % rows),
                );
            }
            "enter" => {
                if let Some(row) = self.forms.highlighted {
                    self.fill_form_with(row, window, cx);
                }
            }
            _ => self.close_autofill_list(cx),
        }
        cx.notify();
        true
    }

    /// The keys the list takes from the page while it is open over it:
    /// Enter only while a row is highlighted, so that it otherwise sends the
    /// form as the page has it.
    fn keys_of_autofill_list(&self) -> Vec<KeyPress> {
        let in_view = self.form_site_in_view();
        let open = self.forms.list_open
            && self
                .forms
                .field
                .as_ref()
                .is_some_and(|field| Some(field.tab) == in_view && !field.entries.is_empty());
        if !open {
            return Vec::new();
        }
        let key = |name: &str| KeyPress {
            key: name.to_owned(),
            ctrl: false,
            shift: false,
            alt: false,
            cmd: false,
        };
        let mut keys = vec![key("down"), key("up"), key("escape")];
        if self.forms.highlighted.is_some() {
            keys.push(key("enter"));
        }
        keys
    }

    /// Has the pages leave the list's keys to the window while it is open,
    /// and give them back once it is not.
    fn hold_keys_of_autofill_list(&mut self, window: &Window, cx: &mut Context<Self>) {
        let keys = self.keys_of_autofill_list();
        if keys == self.forms.keys_held {
            return;
        }
        self.forms.keys_held = keys.clone();
        let id = window.window_handle().window_id();
        self.browser
            .update(cx, |browser, _| browser.hold_form_keys(id, keys));
    }

    /// The list of addresses or cards under the field the user is in, when
    /// it is open over the page in view.
    pub(super) fn autofill_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.hold_keys_of_autofill_list(window, cx);
        let in_view = self.form_site_in_view();
        let field = self
            .forms
            .field
            .as_ref()
            .filter(|field| self.forms.list_open && Some(field.tab) == in_view);
        let Some(field) = field else {
            self.pages.set_overlay(pages::Over::AutofillList, None, 1.);
            return None;
        };
        let autofill = self.browser.read(cx).autofill().read(cx);
        let store = autofill.store();
        let suggestions: Vec<Suggestion> = field
            .entries
            .iter()
            .filter_map(|id| match field.kind {
                Kind::Address => store.address(*id).map(|saved| Suggestion {
                    title: saved.address.title().into(),
                    description: saved.address.description().into(),
                }),
                Kind::Card => store.card(*id).map(|saved| Suggestion {
                    title: saved.card.title().into(),
                    description: saved
                        .card
                        .expiry
                        .map(|expiry| format!("Expires {}", expiry.short()))
                        .unwrap_or_default()
                        .into(),
                }),
            })
            .collect();
        let bounds = field.bounds;
        let below = (bounds.x, bounds.y + bounds.height);
        let at = self.pages.in_window(field.tab, below) + gpui::point(px(0.), px(login_list::GAP));
        let shell = cx.weak_entity();
        let on_choose: login_list::RowHandler = Rc::new({
            let shell = shell.clone();
            move |row, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.fill_form_with(row, window, cx));
            }
        });
        let on_point: login_list::RowHandler = Rc::new({
            let shell = shell.clone();
            move |row, _, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.forms.highlighted = Some(row);
                    cx.notify();
                });
            }
        });
        let on_press: login_list::PressHandler = Rc::new({
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, _| shell.forms.list_pressed = true);
            }
        });
        let on_bounds: login_list::BoundsHandler = Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell, _| {
                let overlay = Some((bounds, px(login_list::RADIUS)));
                shell
                    .pages
                    .set_overlay(pages::Over::AutofillList, overlay, scale);
            });
        });
        let list = AutofillList::new(
            field.kind,
            suggestions,
            bounds.width as f32,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        )
        .highlighted(self.forms.highlighted);
        Some(
            layer(anchored().position(at).snap_to_window().child(list))
                .with_priority(1)
                .into_any_element(),
        )
    }

    /// The offer to save over the page in view, as the prompt shows it,
    /// and how far it has come, as the password prompt's. It waits while
    /// the page asks for a permission, or offers to save a password: those
    /// prompts are where it would be.
    pub(super) fn autofill_prompt_in_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(TabId, autofill_prompt::Offered, f32)> {
        let asked_over = self.prompt_in_view().map(|asking| asking.tab);
        let offered = self
            .form_site_in_view()
            .filter(|tab| asked_over != Some(*tab) && self.password_offer_over(*tab, cx).is_none())
            .and_then(|tab| Some((tab, self.autofill_offer_over(tab)?)));
        let showing = offered.is_some();
        if showing {
            self.forms.prompt_last = offered;
        }
        let shown = motion::follow_from(
            "autofill-prompt-shown",
            0.,
            if showing { 1. } else { 0. },
            if showing {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        // Not while it comes or goes: the page shows through it.
        self.forms.prompt_settled = showing && shown >= 1.;
        if !self.forms.prompt_settled {
            self.pages
                .set_overlay(pages::Over::AutofillPrompt, None, 1.);
        }
        if !showing && shown <= 0. {
            self.forms.prompt_last = None;
        }
        let (tab, offered) = self.forms.prompt_last.clone().filter(|_| shown > 0.)?;
        Some((tab, offered, shown))
    }

    /// Told where the autofill prompt is: the page leaves the pointer to it
    /// there, once it is in its place.
    pub(super) fn autofill_prompt_bounds(
        &self,
        cx: &Context<Self>,
    ) -> crate::password_prompt::BoundsHandler {
        let shell = cx.weak_entity();
        Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell: &mut Shell, _| {
                if shell.forms.prompt_settled {
                    let overlay = Some((bounds, px(crate::password_prompt::RADIUS)));
                    shell
                        .pages
                        .set_overlay(pages::Over::AutofillPrompt, overlay, scale);
                }
            });
        })
    }
}
